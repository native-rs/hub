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
enum Event {
    Checked(Offers, Issues, BTreeMap<String, crate::releases::Target>),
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
    current: BTreeMap<String, crate::releases::Target>,
    failed: Option<&'static str>,
    downloading: Option<String>,
    percent: u8,
    cancel: Arc<AtomicBool>,
    ready: Option<Ready>,
    installing: Option<Ready>,
    // Captured immediately before launching a batch update; never trust a replacement marker.
    batch_start: Option<BatchStart>,
    /// "Обновить всё": what is still to be installed, the one in work first.
    queue: VecDeque<String>,
    total: usize,
    done: usize,
    failures: Issues,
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
            current: BTreeMap::new(),
            failed: None,
            downloading: None,
            percent: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            ready: None,
            installing: None,
            batch_start: None,
            queue: VecDeque::new(),
            total: 0,
            done: 0,
            failures: Issues::new(),
        }
    }
    pub fn state(&self) -> Value {
        json!({"current":self.current.keys().collect::<Vec<_>>(),"checking":self.checking,"checked":self.checked,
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
    /// "Обновить всё": every installed application with a newer release, one after another and without a
    /// wizard. Hub updates itself apart (it has to close), and a move from an old installer or a first
    /// install stays a deliberate click.
    pub fn start_all(&mut self) -> &'static str {
        if self.pending() {
            return "Сначала заверши текущее действие";
        }
        self.queue = self
            .offers
            .iter()
            .filter(|(id, o)| batchable(id, o))
            .map(|(id, _)| id.clone())
            .collect();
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
    pub fn step(&mut self, c: &Catalog) -> Option<(String, Child)> {
        while let Some(id) = self.queue.front().cloned() {
            if self.checking || self.downloading.is_some() {
                return None;
            }
            if let Some(version) = self.ready.as_ref().map(|r| r.offer.version.clone()) {
                match self.launch(c, &id, &version, true) {
                    Ok(child) => return Some((id, child)),
                    Err(e) => self.fail(e),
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
            self.failures.insert(id, reason);
        }
        self.ready = None;
    }
    /// The installer of the queue's first application has ended.
    pub fn installed(&mut self, c: &Catalog, ok: bool) {
        let ready = self.installing.take();
        let start = self.batch_start.take();
        let Some(id) = self.queue.pop_front() else {
            return;
        };
        if !ok {
            self.failures.insert(id, "Установка не завершилась");
            return;
        }
        let verified = start.zip(ready).is_some_and(|(start, ready)| {
            if id != ready.offer.target.id {
                return false;
            }
            let Some(app) = c.find(&id) else { return false };
            if !app.executable.is_file() {
                return false;
            }
            let target = versions::target(c, &id);
            let pe = start
                .check_pe
                .then(|| versions::file_version(&app.executable))
                .flatten();
            start.confirmed(
                &ready.offer,
                &app.executable,
                target.as_ref(),
                pe.as_deref(),
            )
        });
        if verified {
            self.done += 1;
        } else {
            self.failures
                .insert(id, "Мастер завершился, но новая версия не подтверждена");
        }
    }
    /// How "Обновить всё" ended, once: (installed, asked for).
    pub fn outcome(&mut self) -> Option<(usize, usize)> {
        if self.total == 0 || self.queued() {
            return None;
        }
        Some((self.done, std::mem::take(&mut self.total)))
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
    fn begin_check(&mut self) -> bool {
        if self.pending() {
            return false;
        }
        // Keep the last snapshot on screen. Checking is still a busy state:
        // no queued updates, downloads or installs can consume these offers.
        self.checking = true;
        self.failed = None;
        self.failures.clear();
        self.next = Instant::now() + Duration::from_secs(6 * 3600);
        true
    }
    pub fn check(&mut self, c: &Catalog) -> &'static str {
        if !self.begin_check() {
            return "Сначала заверши текущее действие";
        }
        let mut targets = vec![];
        let mut issues = Issues::new();
        if let Some(hub) = versions::target(c, "native.hub") {
            targets.push(hub);
        }
        for id in packages::ids() {
            if let Some(t) = versions::target(c, &id) {
                targets.push(t);
            } else {
                let reason = match id.as_str() {
                    "native.pack" => "Проверь установки Pack в параметрах Windows",
                    "native.shell" => "Проверь установку Shell в параметрах Windows",
                    _ => "Не удалось определить версию",
                };
                issues.insert(id, reason);
            }
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let client = Client::new();
            let mut offers = Offers::new();
            let mut current = BTreeMap::new();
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
                    Ok(None) => {
                        current.insert(target.id.clone(), target);
                    }
                    Err(err) => {
                        if crate::releases::blocks_remaining_checks(err) {
                            blocked = Some(err);
                        }
                        issues.insert(target.id, err);
                    }
                }
            }
            let _ = tx.send(Event::Checked(offers, issues, current));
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
        if id == "native.path" && versions::path_switch(c).is_some() {
            return "Полный Path уже установлен. Переключи его в Hub.";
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
                Event::Checked(mut offers, issues, mut current) => {
                    current.retain(|id, t| versions::target(c, id).as_ref() == Some(t));
                    self.current = current;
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
        self.current
            .retain(|id, t| versions::target(c, id).as_ref() == Some(t));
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
        if id == "native.shell" && quiet {
            return Err("Shell обновляется отдельно");
        }
        if o.migration && quiet {
            return Err("Для перехода на новую установку нужен мастер");
        }
        if id == "native.path" && o.migration && versions::path_switch(c).is_some() {
            return Err("Полный Path уже установлен. Переключи его в Hub.");
        }
        let path = ready.dir.path().join(&o.name);
        let _guard = packages::check_file(&path, o.size, &o.sha256)
            .map_err(|_| "Файл изменён. Загрузи его заново.")?;
        if id == "native.shell" {
            if !crate::shell_package::matches(&_guard, version, false) {
                return Err("Недопустимый установщик Shell");
            }
            if !o.fresh {
                versions::disable_shell(c)?;
            }
        }
        if quiet
            && !closes_application(&path)
            && c.find(id).is_some_and(|app| in_use(&app.executable))
        {
            return Err("Закрой приложение и повтори обновление");
        }
        let batch_start = if quiet {
            let app = c
                .find(id)
                .ok_or("Установка изменилась. Проверь обновления заново.")?;
            Some(BatchStart {
                check_pe: versions::file_version(&app.executable).as_deref()
                    == Some(o.target.version.as_str()),
                executable: app.executable,
            })
        } else {
            None
        };
        let mut installer = Command::new(path);
        if quiet {
            installer.args(QUIET);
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
            self.batch_start = batch_start;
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
        .and_then(|mut f| {
            f.seek(SeekFrom::End(-8))
                .and_then(|_| f.read_exact(&mut end))
        })
        .is_ok_and(|_| &end == b"NATIVE\x01\0")
}
/// Windows refuses write access to the file of a running program.
fn in_use(executable: &std::path::Path) -> bool {
    executable.is_file()
        && std::fs::OpenOptions::new()
            .write(true)
            .open(executable)
            .is_err()
}
struct BatchStart {
    executable: PathBuf,
    // Some historical applications do not version their PE. Only use this as a witness
    // when it agreed with the original registered version before starting the update.
    check_pe: bool,
}
impl BatchStart {
    fn confirmed(
        &self,
        offer: &Offer,
        exe: &std::path::Path,
        target: Option<&crate::releases::Target>,
        pe: Option<&str>,
    ) -> bool {
        exe == self.executable.as_path()
            && target.is_some_and(|t| {
                t.id == offer.target.id
                    && t.channel == offer.target.channel
                    && t.version == offer.version
            })
            && (!self.check_pe || pe == Some(offer.version.as_str()))
    }
}
fn batchable(id: &str, o: &Offer) -> bool {
    !matches!(id, "native.hub" | "native.shell") && !o.fresh && !o.migration
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::releases::{Channel, Target};

    #[test]
    fn batch_exit_zero_is_not_proof_of_an_in_place_update() {
        let original = Target {
            id: "native.pack".into(),
            version: "0.3.2".into(),
            channel: Channel::Preview,
        };
        let offer = crate::releases::test_pack_offer(original.clone());
        let target = Target {
            version: offer.version.clone(),
            ..original.clone()
        };
        let exe = std::path::Path::new(r"C:\Programs\Pack\Pack.exe");
        let mut start = BatchStart {
            executable: exe.to_owned(),
            check_pe: true,
        };
        assert!(start.confirmed(&offer, exe, Some(&target), Some("0.3.3")));
        assert!(!start.confirmed(&offer, exe, Some(&original), Some("0.3.2")));
        assert!(!start.confirmed(&offer, exe, Some(&target), Some("0.3.2")));
        assert!(!start.confirmed(&offer, exe, Some(&target), None));
        assert!(!start.confirmed(&offer, exe, None, Some("0.3.3")));
        assert!(!start.confirmed(
            &offer,
            std::path::Path::new(r"C:\Other\Pack.exe"),
            Some(&target),
            Some("0.3.3")
        ));
        let other_family = Target {
            channel: Channel::Stable,
            ..target.clone()
        };
        assert!(!start.confirmed(&offer, exe, Some(&other_family), Some("0.3.3")));
        let other_id = Target {
            id: "native.find".into(),
            ..target.clone()
        };
        assert!(!start.confirmed(&offer, exe, Some(&other_id), Some("0.3.3")));
        start.check_pe = false;
        assert!(start.confirmed(&offer, exe, Some(&target), None));
        assert!(!start.confirmed(&offer, exe, Some(&original), None));
    }
    #[test]
    #[ignore = "requires official Peek 0.1.1 installed on a disposable Windows runner"]
    fn batch_exit_zero_on_unchanged_real_install_is_not_success() {
        let c = Catalog::current().unwrap();
        let id = "native.peek";
        let target = versions::target(&c, id).unwrap();
        assert_eq!(target.version, "0.1.1");
        let exe = c.find(id).unwrap().executable;
        assert_eq!(versions::file_version(&exe).as_deref(), Some("0.1.1"));
        let mut offer = crate::releases::test_pack_offer(target);
        offer.version = "0.1.2".into();
        let tmp = tempfile::tempdir().unwrap();
        let mut online = Online::new(tmp.path().join("updates"));
        online.queue.push_back(id.to_owned());
        online.total = 1;
        online.installing = Some(Ready {
            offer,
            dir: tempfile::tempdir_in(tmp.path()).unwrap(),
        });
        online.batch_start = Some(BatchStart {
            executable: exe,
            check_pe: true,
        });
        online.installed(&c, true); // Simulate only the child's exit; actual on-disk installation is untouched.
        assert_eq!(online.outcome(), Some((0, 1)));
        assert_eq!(
            online.failures.get(id).copied(),
            Some("Мастер завершился, но новая версия не подтверждена")
        );
        assert_eq!(versions::target(&c, id).unwrap().version, "0.1.1");
    }
    #[test]
    fn refresh_retains_previous_snapshot_but_blocks_actions_until_result() {
        let temp = tempfile::tempdir().unwrap();
        let catalog = Catalog::new(temp.path().to_owned()).unwrap();
        let mut online = Online::new(temp.path().join("updates"));
        assert!(online.begin_check());
        assert_eq!(online.state()["checked"], Value::Null);
        online.checking = false;
        online.checked = Some(10);
        let id = String::from("native.pack");
        let target = Target {
            id: id.clone(),
            version: "0.3.2".into(),
            channel: Channel::Preview,
        };
        online
            .offers
            .insert(id.clone(), crate::releases::test_pack_offer(target));
        online
            .issues
            .insert("native.shell".into(), "Предыдущая проверка");
        assert!(online.begin_check());
        assert!(!online.begin_check());
        assert_eq!(online.state()["checked"], 10);
        assert!(online.state()["offers"][&id].is_object());
        assert!(online.state()["issues"]["native.shell"].is_string());
        assert_eq!(online.start_all(), "Сначала заверши текущее действие");
        assert_eq!(
            online.download(&catalog, &id, "0.3.3"),
            "Сначала заверши текущее действие"
        );

        online
            .tx
            .send(Event::Checked(
                Offers::new(),
                BTreeMap::from([(id.clone(), "Нет соединения с GitHub")]),
                BTreeMap::new(),
            ))
            .unwrap();
        assert!(online.poll(&catalog));
        assert_eq!(online.state()["checking"], false);
        assert!(online.state()["offers"][&id].is_null());
        assert_eq!(online.state()["issues"][&id], "Нет соединения с GitHub");
        assert!(online.state()["checked"].is_number());
    }
}
