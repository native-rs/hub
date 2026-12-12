use crate::{
    account, packages,
    releases::{Client, Offer, Ready, Result, STOP},
    versions,
};
use native_contracts::runtime::Catalog;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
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
    Checked(Offers, Issues),
    Progress(u8),
    Finished(Result<Ready>),
}
pub struct Online {
    folder: PathBuf,
    events: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
    connected: bool,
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
            connected: account::token().is_some(),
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
        }
    }
    pub fn state(&self) -> Value {
        json!({"connected":self.connected,"checking":self.checking,"checked":self.checked,
            "offers":self.offers,"issues":self.issues,"error":self.failed,"downloading":self.downloading,
            "percent":self.percent,"ready":self.ready.as_ref().map(|r|&r.offer.target.id)})
    }
    pub fn busy(&self) -> bool {
        self.checking || self.downloading.is_some()
    }
    pub fn transferring(&self) -> bool {
        self.downloading.is_some() || self.ready.is_some()
    }
    pub fn pending(&self) -> bool {
        self.busy() || self.ready.is_some()
    }
    pub fn credentials_changed(&mut self) {
        self.connected = account::token().is_some();
        self.offers.clear();
        self.issues.clear();
        self.checked = None;
        self.failed = None;
        self.next = Instant::now();
    }
    pub fn due(&self) -> bool {
        self.connected && !self.pending() && Instant::now() >= self.next
    }
    pub fn check(&mut self, c: &Catalog) -> &'static str {
        if self.pending() {
            return "Сначала заверши текущее действие";
        }
        self.next = Instant::now() + Duration::from_secs(6 * 3600);
        let mut targets = vec![];
        let mut issues = Issues::new();
        for app in c.list() {
            if native_contracts::runtime::component(&app.id).is_none()
                || matches!(
                    app.id.as_str(),
                    "native.hub" | "native.ctrl" | "native.shift"
                )
            {
                continue;
            }
            if let Some(t) = versions::target(c, &app.id) {
                targets.push(t)
            } else {
                issues.insert(app.id, "Не удалось определить версию");
            }
        }
        if let Some(hub) = versions::target(c, "native.hub") {
            targets.push(hub)
        }
        let tx = self.tx.clone();
        let token = account::token();
        self.connected = token.is_some();
        self.checking = true;
        self.failed = None;
        std::thread::spawn(move || {
            let client = Client::new(token);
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
        if self.pending() {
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
            let result = Client::new(account::token()).download(&o, &dir, &stop, |p| {
                let _ = tx.send(Event::Progress(p));
            });
            let _ = tx.send(Event::Finished(result));
        });
        ""
    }
    pub fn cancel(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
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
            self.ready = None;
            self.failed = Some("Установка изменилась. Проверь обновления заново.")
        }
    }
    pub fn launch(&mut self, c: &Catalog, id: &str, version: &str) -> Result<Child> {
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
        let child = Command::new(path)
            .current_dir(ready.dir.path())
            .spawn()
            .map_err(|_| "Не удалось открыть мастер установки")?;
        self.installing = Some(ready);
        Ok(child)
    }
    pub fn finished(&mut self) {
        self.installing = None;
    }
}
