use crate::{
    packages,
    releases::{Client, Offer, Ready, Result, STOP},
    versions,
};
use native_contracts::runtime::Catalog;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};

type Offers = BTreeMap<String, Offer>;
type Issues = BTreeMap<String, &'static str>;
type Failures = BTreeMap<String, String>;
pub type Replacement = (PathBuf, Vec<String>, PathBuf);
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedOutcome {
    done: usize,
    total: usize,
    expected_hub: String,
    failures: Failures,
    #[serde(default)]
    old_hub: Option<Replacement>,
}
enum Event {
    Checked(Offers, Issues),
    Progress(u8),
    Finished(Result<Ready>),
}
pub struct Online {
    folder: PathBuf,
    events: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
    checking: bool,
    checked: Option<u64>,
    next: Instant,
    offers: Offers,
    issues: Issues,
    failed: Option<&'static str>,
    downloading: Option<String>,
    percent: u8,
    cancel: Arc<AtomicBool>,
    ready: Option<Ready>,
    installing: Option<Ready>,
    /// "Обновить всё": what is still to be installed, the one in work first.
    queue: VecDeque<String>,
    total: usize,
    done: usize,
    failures: Failures,
}
impl Online {
    pub fn new(folder: PathBuf) -> Self {
        let (tx, events) = mpsc::channel();
        // A self-update may have closed the old Hub before its installer exited.
        if let Ok(entries) = std::fs::read_dir(&folder) {
            for d in entries.flatten() {
                if d.file_name().to_string_lossy().starts_with("native-hub-")
                    && d.file_type().is_ok_and(|t| t.is_dir())
                    && d.metadata().and_then(|m| m.modified()).is_ok_and(|t| {
                        t.elapsed()
                            .is_ok_and(|age| age > Duration::from_secs(86400))
                    })
                {
                    if let Ok(files) = std::fs::read_dir(d.path()) {
                        for f in files.flatten() {
                            let name = f.file_name();
                            let n = name.to_string_lossy();
                            if n.ends_with(".exe")
                                && n.contains("Setup-")
                                && f.file_type().is_ok_and(|t| t.is_file())
                            {
                                let _ = std::fs::remove_file(f.path());
                            }
                        }
                    }
                    let _ = std::fs::remove_dir(d.path());
                }
            }
        }
        Self {
            folder,
            events,
            tx,
            checking: false,
            checked: None,
            next: Instant::now(),
            offers: Offers::new(),
            issues: Issues::new(),
            failed: None,
            downloading: None,
            percent: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            ready: None,
            installing: None,
            queue: VecDeque::new(),
            total: 0,
            done: 0,
            failures: Failures::new(),
        }
    }
    pub fn state(&self) -> Value {
        json!({"checking":self.checking,"checked":self.checked,
            "offers":self.offers,"issues":self.issues,"error":self.failed,"downloading":self.downloading,
            "percent":self.percent,"ready":self.ready.as_ref().map(|r|&r.offer.target.id),
            "queue":self.queue,"total":self.total,"failures":self.failures})
    }
    pub fn busy(&self) -> bool {
        self.checking || self.downloading.is_some() || self.queued()
    }
    pub fn queued(&self) -> bool {
        !self.queue.is_empty()
    }
    /// "Обновить всё": every installed application with a newer release, including legacy
    /// installations and Light Path -> Rebuilt, one after another without a wizard. Hub updates
    /// itself last and shows the saved batch outcome after restarting.
    pub fn start_all(&mut self) -> &'static str {
        if self.pending() {
            return "Сначала заверши текущее действие";
        }
        let mut list: Vec<String> = self
            .offers
            .iter()
            .filter(|(_, o)| batchable(o))
            .map(|(id, _)| id.clone())
            .collect();
        list.sort_by_key(|id| id == "native.hub");
        self.queue = list.into();
        self.total = self.queue.len();
        self.done = 0;
        self.failures.clear();
        self.failed = None;
        if self.queue.is_empty() {
            return "Нет обновлений для установки";
        }
        ""
    }
    /// Moves the queue on while nothing is being installed: starts the next download, or the installer of
    /// what has just been downloaded.
    pub fn step(&mut self, c: &Catalog) -> Option<(String, Child, Option<Replacement>)> {
        while let Some(id) = self.queue.front().cloned() {
            if self.checking || self.downloading.is_some() {
                return None;
            }
            if let Some(version) = self.ready.as_ref().map(|r| r.offer.version.clone()) {
                let old = if id == "native.hub" {
                    None
                } else {
                    c.find(&id).and_then(|app| {
                        versions::former(&app)
                            .map(|(program, arguments)| (program, arguments, app.executable))
                    })
                };
                if let Some((_, ref arguments, ref old_exe)) = old
                    && !arguments.iter().any(|a| a == "/silent")
                    && in_use(old_exe)
                {
                    self.fail("Закрой приложение и повтори обновление");
                    continue;
                }
                if id == "native.hub" {
                    self.save_outcome(&version);
                }
                match self.launch(c, &id, &version, true) {
                    Ok(child) => return Some((id, child, old)),
                    Err(e) => {
                        if id == "native.hub" {
                            let _ = std::fs::remove_file(self.outcome_path());
                        }
                        self.fail(e);
                    }
                }
                continue;
            }
            let Some(version) = self.offers.get(&id).map(|o| o.version.clone()) else {
                // Updated or removed meanwhile.
                self.queue.pop_front();
                continue;
            };
            match self.fetch(c, &id, &version) {
                "" => return None,
                e => self.fail(e),
            }
        }
        None
    }
    fn fail(&mut self, reason: &'static str) {
        if let Some(id) = self.queue.pop_front() {
            self.failures.insert(id, reason.to_owned());
        }
        self.ready = None;
    }
    /// The installer of the queue's first application has ended.
    pub fn installed(&mut self, ok: bool) {
        self.installing = None;
        match self.queue.pop_front() {
            Some(_) if ok => self.done += 1,
            Some(id) => {
                self.failures.insert(id, "Установка не завершилась".to_owned());
            }
            None => {}
        }
    }
    /// How "Обновить всё" ended, once: (installed, asked for).
    pub fn outcome(&mut self) -> Option<(usize, usize)> {
        if self.total == 0 || self.queued() {
            return None;
        }
        Some((self.done, std::mem::take(&mut self.total)))
    }
    fn outcome_path(&self) -> PathBuf {
        self.folder.with_file_name("batch-outcome.json")
    }
    fn save_outcome(&self, expected_hub: &str) {
        self.write_outcome(SavedOutcome {
            done: self.done,
            total: self.total,
            expected_hub: expected_hub.to_owned(),
            failures: self.failures.clone(),
            old_hub: versions::former_hub(),
        });
    }
    /// Persists the old Stable Hub uninstaller for a single-click migration to Preview Hub.
    pub fn save_hub_cleanup(&self, expected_hub: &str) {
        let Some(old_hub) = versions::former_hub() else {
            return;
        };
        self.write_outcome(SavedOutcome {
            done: 0,
            total: 0,
            expected_hub: expected_hub.to_owned(),
            failures: Failures::new(),
            old_hub: Some(old_hub),
        });
    }
    fn write_outcome(&self, saved: SavedOutcome) {
        let path = self.outcome_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec(&saved) {
            let _ = std::fs::write(path, bytes);
        }
    }
    /// Restores and clears the batch summary and any pending Stable Hub cleanup saved before restart.
    pub fn take_saved_outcome(
        &mut self,
        current_hub_version: &str,
    ) -> (Option<(usize, usize)>, Option<Replacement>) {
        let path = self.outcome_path();
        let Ok(bytes) = std::fs::read(&path) else {
            return (None, None);
        };
        let _ = std::fs::remove_file(&path);
        let Ok(mut saved) = serde_json::from_slice::<SavedOutcome>(&bytes) else {
            return (None, None);
        };
        let updated = current_hub_version == saved.expected_hub;
        let old_hub = if updated {
            saved.old_hub.filter(|(.., old_exe)| {
                std::env::current_exe().ok().is_some_and(|cur| {
                    cur.parent()
                        .zip(old_exe.parent())
                        .is_some_and(|(a, b)| match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
                            (Ok(a), Ok(b)) => a != b,
                            _ => !a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
                        })
                })
            })
        } else {
            None
        };
        if saved.total == 0 {
            return (None, old_hub);
        }
        let done = if updated {
            saved.done + 1
        } else {
            saved
                .failures
                .insert("native.hub".to_owned(), "Установка не завершилась".to_owned());
            saved.done
        };
        self.failures = saved.failures;
        (Some((done, saved.total)), old_hub)
    }
    pub fn pending(&self) -> bool {
        self.busy() || self.ready.is_some()
    }
    fn occupied(&self) -> bool {
        self.checking || self.downloading.is_some() || self.ready.is_some()
    }
    pub fn due(&self) -> bool {
        !self.pending() && Instant::now() >= self.next
    }
    /// Marks cached release offers as stale after local installations change without touching the network.
    pub fn mark_stale(&mut self) {
        self.checked = None;
    }
    pub fn check(&mut self, c: &Catalog) -> &'static str {
        if self.pending() {
            return "Сначала заверши текущее действие";
        }
        self.offers.clear();
        self.issues.clear();
        self.failures.clear();
        self.checked = None;
        self.next = Instant::now() + Duration::from_secs(6 * 3600);
        let mut targets = vec![];
        let mut issues = Issues::new();
        if let Some(hub) = versions::target(c, "native.hub") {
            targets.push(hub);
        }
        for id in packages::ids() {
            if let Some(t) = versions::target(c, &id) {
                targets.push(t);
            } else {
                issues.insert(id, "Не удалось определить версию");
            }
        }
        let tx = self.tx.clone();
        self.checking = true;
        self.failed = None;
        std::thread::spawn(move || {
            let client = Client::new();
            let mut offers = Offers::new();
            let mut blocked = None;
            for target in targets {
                if let Some(reason) = blocked {
                    issues.insert(target.id, reason);
                    continue;
                }
                match client.check(&target) {
                    Ok(Some(o)) => {
                        offers.insert(target.id, o);
                    }
                    Ok(None) => {}
                    Err(err) => {
                        if crate::releases::blocks_remaining_checks(err) {
                            blocked = Some(err);
                        }
                        issues.insert(target.id, err);
                    }
                }
            }
            let _ = tx.send(Event::Checked(offers, issues));
        });
        ""
    }
    pub fn download(&mut self, c: &Catalog, id: &str, version: &str) -> &'static str {
        if self.queued() {
            return "Сначала заверши текущее действие";
        }
        self.fetch(c, id, version)
    }
    fn fetch(&mut self, c: &Catalog, id: &str, version: &str) -> &'static str {
        if self.occupied() {
            return "Сначала заверши текущее действие";
        }
        let Some(o) = self
            .offers
            .get(id)
            .filter(|o| o.version == version && versions::target(c, id).as_ref() == Some(&o.target))
            .cloned()
        else {
            return "Проверь обновления ещё раз";
        };
        if std::fs::create_dir_all(&self.folder).is_err() {
            return "Не удалось создать папку загрузок";
        }
        self.downloading = Some(id.to_owned());
        self.percent = 0;
        self.failed = None;
        let tx = self.tx.clone();
        let dir = self.folder.clone();
        self.cancel = Arc::new(AtomicBool::new(false));
        let stop = self.cancel.clone();
        std::thread::spawn(move || {
            let result = Client::new().download(&o, &dir, &stop, |p| {
                let _ = tx.send(Event::Progress(p));
            });
            let _ = tx.send(Event::Finished(result));
        });
        ""
    }
    pub fn cancel(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        // An installer already running finishes; nothing after it starts.
        self.queue.truncate(usize::from(self.installing.is_some()));
        // Stopped by hand: no summary of the batch afterwards.
        self.total = 0;
        self.ready = None;
        self.failed = None;
    }
    pub fn poll(&mut self, c: &Catalog) -> bool {
        let mut refresh = false;
        while let Ok(event) = self.events.try_recv() {
            refresh = true;
            match event {
                Event::Progress(p) => self.percent = p,
                Event::Checked(mut offers, issues) => {
                    offers.retain(|id, o| versions::target(c, id).as_ref() == Some(&o.target));
                    self.offers = offers;
                    self.issues = issues;
                    self.checking = false;
                    self.checked = SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .ok()
                        .map(|t| t.as_secs());
                }
                Event::Finished(result) => {
                    self.downloading = None;
                    if !self.cancel.load(Ordering::Relaxed) {
                        match result {
                            Ok(r) => {
                                self.ready = Some(r);
                                self.invalidate(c);
                            }
                            Err(STOP) => {}
                            Err(e) if self.queued() => self.fail(e),
                            Err(e) => self.failed = Some(e),
                        }
                    }
                }
            }
        }
        refresh
    }
    pub fn invalidate(&mut self, c: &Catalog) {
        self.offers
            .retain(|id, o| versions::target(c, id).as_ref() == Some(&o.target));
        if let Some(r) = &self.ready
            && !self.offers.contains_key(&r.offer.target.id)
        {
            if self.queued() {
                self.fail("Установка изменилась");
            } else {
                self.ready = None;
                self.failed = Some("Установка изменилась. Проверь обновления заново.")
            }
        }
    }
    pub fn launch(&mut self, c: &Catalog, id: &str, version: &str, quiet: bool) -> Result<Child> {
        let ready = self.ready.take().ok_or("Сначала загрузи обновление")?;
        let o = &ready.offer;
        if id != o.target.id
            || version != o.version
            || versions::target(c, id).as_ref() != Some(&o.target)
        {
            return Err("Установка изменилась. Проверь обновления заново.");
        }
        let path = ready.dir.path().join(&o.name);
        let _guard = packages::check_file(&path, o.size, &o.sha256)
            .map_err(|_| "Файл изменён. Загрузи его заново.")?;
        if quiet && !closes_application(&path) && c.find(id).is_some_and(|app| in_use(&app.executable)) {
            return Err("Закрой приложение и повтори обновление");
        }
        let mut installer = Command::new(path);
        if quiet {
            installer.args(QUIET);
            if id == "native.hub" {
                installer.arg("/launch");
            }
        }
        let child = installer
            .current_dir(ready.dir.path())
            .spawn()
            .map_err(|_| "Не удалось открыть мастер установки")?;
        if id == "native.hub" {
            // The updater runs after Hub exits. Let the next launch clean this directory.
            let _ = ready.dir.keep();
        } else {
            self.installing = Some(ready);
        }
        Ok(child)
    }
}
/// No wizard, whichever installer the release carries: the native. one reads `/silent`, the Inno Setup
/// ones before it `/VERYSILENT` and the rest, the NSIS ones `/S`; each ignores what it does not know.
const QUIET: [&str; 7] = [
    "/silent",
    "/VERYSILENT",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/CLOSEAPPLICATIONS",
    "/RESTARTAPPLICATIONS",
    "/S",
];
/// The native. installer closes the running application and starts it again. The NSIS ones before it
/// skip a program file that is in use without a word and still record the new version.
fn closes_application(installer: &std::path::Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let mut end = [0; 8];
    std::fs::File::open(installer)
        .and_then(|mut f| f.seek(SeekFrom::End(-8)).and_then(|_| f.read_exact(&mut end)))
        .is_ok_and(|_| &end == b"NATIVE\x01\0")
}
/// Windows returns ERROR_SHARING_VIOLATION (32) when an executable is currently running.
fn in_use(executable: &std::path::Path) -> bool {
    executable.is_file()
        && matches!(
            std::fs::OpenOptions::new().write(true).open(executable),
            Err(e) if e.raw_os_error() == Some(32)
        )
}
fn batchable(o: &Offer) -> bool {
    !o.fresh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::releases::{Channel, Target};

    fn offer(id: &str, version: &str, channel: Channel, migration: bool, fresh: bool) -> Offer {
        Offer {
            target: Target { id: id.into(), version: "0.1.0".into(), channel },
            version: version.into(),
            size: 1024,
            migration,
            fresh,
            asset: 1,
            sha256: "0".repeat(64),
            name: "setup.exe".into(),
        }
    }

    #[test]
    fn start_all_includes_migrations_and_places_hub_last() {
        let dir = tempfile::tempdir().unwrap();
        let mut online = Online::new(dir.path().join("updates"));
        online.offers.insert("native.hub".into(), offer("native.hub", "0.6.5", Channel::Preview, false, false));
        online.offers.insert("native.srez".into(), offer("native.srez", "0.1.17", Channel::Former, true, false));
        online.offers.insert("native.path".into(), offer("native.path", "0.3.70", Channel::Legacy, true, false));
        online.offers.insert("native.peek".into(), offer("native.peek", "0.3.5", Channel::Preview, false, true));

        assert_eq!(online.start_all(), "");
        let order: Vec<&str> = online.queue.iter().map(String::as_str).collect();
        assert_eq!(order, vec!["native.path", "native.srez", "native.hub"]);
        assert_eq!(online.total, 3);
    }

    #[test]
    fn saved_outcome_restores_summary_after_hub_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut before = Online::new(dir.path().join("updates"));
        before.done = 2;
        before.total = 3;
        before.save_outcome("0.6.5");

        let mut after_ok = Online::new(dir.path().join("updates"));
        assert_eq!(after_ok.take_saved_outcome("0.6.5").0, Some((3, 3)));
        assert!(after_ok.failures.is_empty());
        assert_eq!(after_ok.take_saved_outcome("0.6.5").0, None);

        before.save_outcome("0.6.5");
        let mut after_fail = Online::new(dir.path().join("updates"));
        assert_eq!(after_fail.take_saved_outcome("0.6.4").0, Some((2, 3)));
        assert!(after_fail.failures.contains_key("native.hub"));
    }
}
