use super::*;
use crate::desktop::{self, Desktop};
use gpui::{Context, Div, IntoElement, KeyDownEvent, Window, div, prelude::*, px};
use native_bridge::instance::SingleInstance;
use serde_json::{Value, json};
use std::{ptr::null, sync::mpsc, time::Duration};
use windows_sys::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    w,
};
#[derive(serde::Serialize, serde::Deserialize)]
struct Preferences {
    list: bool,
    alphabetical: bool,
    #[serde(default = "automatic_checks")]
    automatic: bool,
    /// The one shared icon of native. in the notification area; off unless the user asks for it.
    #[serde(default)]
    tray: bool,
}
fn automatic_checks() -> bool { true }

impl Default for Preferences {
    fn default() -> Self {
        Self { list: false, alphabetical: false, automatic: true, tray: false }
    }
}

fn update_count(data: &Value) -> usize {
    data["online"]["offers"].as_object().into_iter().flatten()
        .filter(|(_, o)| o["fresh"] != true).count()
}

fn fit_window(width: f32, height: f32) -> (f32, f32) {
    ((width - 48.).clamp(600., 1152.), (height - 76.).clamp(414., 764.))
}

fn initial_size() -> (f32, f32) {
    // Size the client area in logical pixels and leave room for the Windows frame.
    let mut rect = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, std::ptr::addr_of_mut!(rect).cast(), 0)
    };
    if ok == 0 { return (900., 580.); }
    let scale = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }.max(96) as f32 / 96.;
    fit_window((rect.right - rect.left) as f32 / scale, (rect.bottom - rect.top) as f32 / scale)
}

fn columns(width: f32, rail: f32) -> usize {
    ((width - rail - 24.) / 264.).floor().clamp(1., 4.) as usize
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = match SingleInstance::acquire(&ID[7..]) {
        Ok(g) => g,
        Err(native_bridge::instance::InstanceError::AlreadyRunning) => {
            unsafe {
                let old = FindWindowW(null(), w!("native. / Hub"));
                if !old.is_null() {
                    ShowWindow(old, SW_RESTORE);
                    SetForegroundWindow(old);
                }
            }
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    let catalog = Catalog::current()?;
    if ID == "native.hub" {
        std::thread::spawn(|| {
            let _ = native_bridge::host::serve(false);
        });
    }
    desktop::open(
        "native. / Hub",
        initial_size(),
        (600., 414.),
        false,
        "Поиск по каталогу",
        Box::new(move |target| {
            let (send, events) = mpsc::sync_channel::<Command>(32);
            let (publish, updates) = async_channel::bounded::<Value>(8);
            let tray_send = send.clone();
            std::thread::spawn(move || {
                let mut previous = None;
                let mut active: Option<(String, std::process::Child)> = None;
                let prefs_path =
                    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
                        .join("native/native.hub/catalog.json");
                let mut preferences = std::fs::read(&prefs_path)
                    .ok()
                    .filter(|v| v.len() < 512)
                    .and_then(|v| serde_json::from_slice::<Preferences>(&v).ok())
                    .unwrap_or_default();
                crate::tray::set(preferences.tray, target as isize, &tray_send);
                let mut online = online::Online::new(prefs_path.with_file_name("updates"));
                let mut core = control::Control::default();
                core.sync(&catalog);
                let mut last_poll = std::time::Instant::now();
                let mut last_scan = std::time::Instant::now();
                let mut subscription = native_contracts::runtime::Subscription::new(&catalog);
                let mut last_discovery = std::time::Instant::now();
                loop {
                    let delay = if core.has_keys() {
                        Duration::from_millis(65)
                    } else if online.busy() {
                        Duration::from_millis(120)
                    } else if active.is_some() {
                        Duration::from_millis(450)
                    } else {
                        Duration::from_secs(2)
                    };
                    let mut status = "";
                    let mut refresh = match events.recv_timeout(delay) {
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if let Some(id) = core.pressed() {
                                status = perform(&catalog, Command::Open { id })
                                    .unwrap_or("Не удалось открыть приложение");
                                true
                            } else if !online.busy()
                                && active.is_none()
                                && last_poll.elapsed() < Duration::from_secs(1)
                            {
                                continue;
                            } else {
                                false
                            }
                        }
                        Ok(Command::Core { change }) => {
                            status = core.change(&catalog, change).err().unwrap_or("");

                            true
                        }
                        Ok(cmd @ (Command::Preferences { .. }
                        | Command::AutoCheck { .. }
                        | Command::Tray { .. })) => {
                            match cmd {
                                Command::Preferences { list, alphabetical } => {
                                    preferences.list = list;
                                    preferences.alphabetical = alphabetical
                                }
                                Command::AutoCheck { enabled } => preferences.automatic = enabled,
                                Command::Tray { enabled } => {
                                    preferences.tray = enabled;
                                    crate::tray::set(enabled, target as isize, &tray_send);
                                }
                                _ => unreachable!(),
                            }
                            if std::fs::create_dir_all(prefs_path.parent().unwrap())
                                .and_then(|_| {
                                    std::fs::write(&prefs_path, serde_json::to_vec(&preferences)?)
                                })
                                .is_err()
                            {
                                status = "Не удалось сохранить настройки";
                            }
                            true
                        }
                        Ok(Command::CheckUpdates) => {
                            if active.is_none() {
                                status = online.check(&catalog)
                            } else {
                                status = "Сначала заверши установку"
                            }
                            true
                        }
                        Ok(Command::Download { id, version }) => {
                            if active.is_none() {
                                status = online.download(&catalog, &id, &version)
                            } else {
                                status = "Сначала заверши установку"
                            }
                            true
                        }
                        Ok(Command::UpdateAll) => {
                            status = if active.is_none() {
                                online.start_all()
                            } else {
                                "Сначала заверши установку"
                            };
                            true
                        }
                        Ok(Command::CancelDownload) => {
                            online.cancel();
                            true
                        }
                        Ok(Command::Apply { id, version }) => {
                            if online.queued() {
                                status = "Сначала заверши текущее действие"
                            } else if active.is_none() {
                                match online.launch(&catalog, &id, &version, false) {
                                    Ok(child) => {
                                        if id == ID {
                                            crate::tray::quit(target as isize);
                                        }
                                        active = Some((id, child));
                                    }
                                    Err(msg) => status = msg,
                                }
                            }
                            true
                        }
                        Ok(Command::Refresh) => true,
                        Ok(cmd) => {
                            status = perform(&catalog, cmd).unwrap_or_else(|e| {
                                if e.kind() == io::ErrorKind::PermissionDenied {
                                    "Связь отключена"
                                } else {
                                    "Не удалось выполнить команду. Проверь установку."
                                }
                            });
                            true
                        }
                    };
                    if let Some((_, child)) = &mut active {
                        match child.try_wait() {
                            Ok(None) => {}
                            result => {
                                let ok = result.is_ok_and(|s| s.is_some_and(|x| x.success()));
                                if !online.queued() {
                                    status = if ok {
                                        "Мастер завершил работу"
                                    } else {
                                        "Установка отменена или прервана"
                                    };
                                }
                                active = None;
                                online.installed(ok);
                                refresh = true;
                            }
                        }
                    }
                    if online.poll(&catalog) {
                        refresh = true
                    }
                    if active.is_none() {
                        if online.queued() {
                            refresh = true;
                        }
                        if let Some(started) = online.step(&catalog) {
                            active = Some(started);
                        }
                        if let Some((done, total)) = online.outcome() {
                            status = if done == total {
                                "Все обновления установлены"
                            } else if done == 0 {
                                "Обновления не установлены"
                            } else {
                                "Часть обновлений не установлена"
                            };
                            refresh = true;
                        }
                    }
                    if preferences.automatic && active.is_none() && online.due() {
                        online.check(&catalog);
                        refresh = true;
                    }
                    last_poll = std::time::Instant::now();
                    let changed = if refresh || last_discovery.elapsed() >= Duration::from_secs(1) {
                        last_discovery = std::time::Instant::now();
                        subscription.poll(&catalog)
                    } else {
                        None
                    };
                    if (changed.is_some()
                        || !online.busy()
                        || last_scan.elapsed() >= Duration::from_secs(20))
                        && core.sync(&catalog)
                    {
                        refresh = true;
                    }
                    let current = flow_label(&catalog);
                    if !refresh
                        && changed.is_none()
                        && last_scan.elapsed() < Duration::from_secs(20)
                    {
                        if previous != current {
                            let payload = serde_json::json!(current);
                            if publish.send_blocking(json!({"flowOnly":payload})).is_err() {
                                break;
                            }

                            previous = current;
                        }
                        continue;
                    }
                    if changed.is_some()
                        || last_scan.elapsed() >= Duration::from_secs(20)
                        || !status.is_empty()
                    {
                        online.invalidate(&catalog);
                    }
                    last_scan = std::time::Instant::now();
                    let snapshot = subscription.current();
                    let apps = &snapshot.apps;
                    let versions: std::collections::BTreeMap<_, _> = apps
                        .iter()
                        .filter_map(|app| {
                            crate::versions::version(app)
                                .or_else(|| {
                                    snapshot
                                        .manifests
                                        .iter()
                                        .find(|m| m.id.as_str() == app.id)
                                        .map(|m| m.version.clone())
                                })
                                .map(|v| (&app.id, v))
                        })
                        .collect();
                    previous = current;
                    crate::tray::apps(
                        apps.iter()
                            .filter(|app| app.id != ID && app.enabled)
                            .map(|app| (app.id.clone(), app.name.clone()))
                            .collect(),
                    );
                    let payload = serde_json::json!({"core":core.state(apps),"online":online.state(),"preferences":preferences,"apps":apps,"manifests":snapshot.manifests,"rejected":snapshot.rejected,"flow":previous,"status":status,"versions":versions,"installing":active.as_ref().map(|(id,_)|id)});
                    if publish.send_blocking(payload).is_err() {
                        break;
                    }
                }
            });
            let _ = send.try_send(Command::Refresh);
            (
                Box::new(move |v| {
                    if let Ok(cmd) = serde_json::from_value::<Command>(v) {
                        let _ = send.try_send(cmd);
                    }
                }),
                updates,
            )
        }),
    );
    Ok(())
}
fn flow_label(c: &Catalog) -> Option<String> {
    use native_contracts::flow;
    use std::io::Read;
    if !c.enabled(ID)
        || c.resolve("native.flow", Some("flow.transfer.get_status"))
            .is_err()
    {
        return None;
    }
    let file = std::fs::File::open(flow::directory().ok()?.join("current.json")).ok()?;
    let id: String = serde_json::from_reader(file.take(128)).ok()?;
    let status = flow::progress(&id).ok()?;
    let label = match status.state.as_str() {
        "running" if status.total > 0 => {
            return Some(format!(
                "Передача · {} %",
                (100 * status.bytes as u128 / status.total as u128).min(100)
            ));
        }
        "running" => "Передача файлов",
        "verifying" => "Проверка копии",
        "finishing" => "Завершение",
        "scanning" => "Подготовка файлов",
        "queued" => "В очереди",
        "conflict" => "Совпадают имена",
        "confirm" => "Подтвердите перенос",
        "paused" => "На паузе",
        "failed" => "Ошибка передачи",
        _ => return None,
    };
    Some(label.to_owned())
}

use native_ui::{Icon, gpui_kit::gpui_rgb};
fn product_icon(id: &str) -> Icon {
    match id {
        "native.hub" => Icon::Home,
        "native.disk" => Icon::Filter,
        "native.path" => Icon::Folder,
        "native.srez" => Icon::Cut,
        "native.clip" => Icon::Paste,
        "native.flow" => Icon::Copy,
        "native.pack" => Icon::Save,
        "native.run" => Icon::Play,
        "native.find" => Icon::Search,
        "native.peek" => Icon::View,
        "native.note" => Icon::Edit,
        "native.clean" => Icon::Delete,
        "native.dock" => Icon::Pin,
        _ => Icon::Menu,
    }
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}
fn core(change: Value) -> Value {
    json!({"cmd":"core","change":change})
}
use super::catalog::products;
impl Desktop {
    pub(crate) fn receive(&mut self, update: Value, w: &mut Window, cx: &mut Context<Self>) {
        if self.local["closing"].is_null() {
            self.local["closing"] = true.into();
            let hwnd = self.hwnd as isize;
            w.on_window_should_close(cx, move |_, _| {
                if crate::tray::keeps_running() {
                    crate::tray::hide(hwnd);
                    return false;
                }
                crate::tray::remove();
                true
            });
        }
        if let Some(f) = update.get("flowOnly") {
            self.data["flow"] = f.clone();
            return;
        }
        self.theme_name = update["core"]["settings"]["shared"]["theme"]
            .as_str()
            .unwrap_or("system")
            .into();
        self.local["catalog"] = Value::Array(products(&update));
        self.data = update;
    }
    pub(crate) fn act(&mut self, a: Value, w: &mut Window, cx: &mut Context<Self>) {
        match a["ui"].as_str() {
            Some("download") => {
                self.act(json!({"ui":"page","page":"updates"}), w, cx);
                (self.send)(json!({"cmd":"download","id":a["id"],"version":a["version"]}));
            }
            Some("page") => {
                self.page = text(&a["page"]);
                self.local["detail"] = Value::Null;
                self.local["key"] = Value::Null;
                self.local["confirm"] = Value::Null;
                self.reset(w, cx);
                if matches!(self.page.as_str(), "core" | "updates") {
                    w.focus(&self.focus, cx);
                }
            }
            Some("detail") => {
                self.local["detail"] = a["id"].clone();
                w.focus(&self.focus, cx);
            }
            Some("key") => {
                self.local["key"] = a["id"].clone();
                w.focus(&self.focus, cx);
            }
            Some("ask") => {
                self.local["confirm"] = a["action"].clone();
                self.local["migration"] = a["migration"].clone();
                w.focus(&self.focus, cx);
            }
            Some("dismiss") => {
                if self.local["confirm"].is_null() {
                    self.local["detail"] = Value::Null;
                } else {
                    self.local["confirm"] = Value::Null;
                }
                if self.local["detail"].is_null() && !matches!(self.page.as_str(), "core" | "updates") {
                    self.query.update(cx, |v, cx| v.focus(w, cx));
                }
            }
            Some("accept") => {
                self.local["detail"] = Value::Null;
                let cmd = self.local["confirm"].take();
                if !cmd.is_null() {
                    (self.send)(cmd)
                }
            }
            None => (self.send)(a),
            _ => {}
        }
    }
    pub(crate) fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = e.keystroke.key.as_str();
        if !self.local["confirm"].is_null() || !self.local["detail"].is_null() {
            if k == "escape" {
                self.act(json!({"ui":"dismiss"}), w, cx);
            }
            cx.stop_propagation();
            return;
        }
        if e.keystroke.modifiers.control && k == "4" {
            self.act(json!({"ui":"page","page":"updates"}), w, cx);
            return;
        }
        if let Some(id) = self.local["key"].as_str() {
            if k == "escape" {
                self.local["key"] = Value::Null;
                return;
            }
            let key = match k {
                "backspace" | "delete" => Value::Null,
                s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
                    json!(s.to_ascii_uppercase())
                }
                _ => return,
            };
            (self.send)(core(json!({"kind":"shortcut","id":id,"key":key})));
            self.local["key"] = Value::Null;
        } else if k == "escape" {
            self.local["confirm"] = Value::Null;
            self.local["detail"] = Value::Null;
            self.reset(w, cx)
        } else if k == "f5" {
            (self.send)(json!({"cmd":if self.page == "updates" { "check_updates" } else { "refresh" }}))
        }
    }
    fn settings(&self, cx: &mut Context<Self>) -> Div {
        let c = &self.data["core"];
        let settings = &c["settings"];
        let prefs = &settings["shared"];
        let mut theme = self
            .item()
            .flex_wrap()
            .child(self.labels("Оформление", "Общая тема native."));
        let mut list = div();
        if c["broken"] == true {
            list = list.child(
                self.item()
                    .child("Не удаётся прочитать профиль Core. Настройки сохранены."),
            );
        } else {
            for (t, l) in [
                ("system", "Системное"),
                ("light", "Светлое"),
                ("dark", "Тёмное"),
            ] {
                theme = theme.child(self.button(
                    t,
                    l,
                    prefs["theme"] == t,
                    core(json!({"kind":"appearance","theme":t})),
                    cx,
                ));
            }
            let on = prefs["notifications"] == true;
            list = list.child(theme).child(
                self.item()
                    .child(self.labels("Уведомления", "Сообщения о выполненных действиях"))
                    .child(self.theme.toggle_switch(on, Default::default()).id("notifications").cursor_pointer()
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.act(core(json!({"kind":"notifications","enabled":!on})), w, cx);
                            cx.notify();
                        }))),
            );
        }
        let tray = self.data["preferences"]["tray"] == true;
        list = list.child(
            self.item()
                .child(self.labels(
                    "Значок native. в области уведомлений",
                    "Один значок на все приложения. Hub остаётся в фоне после закрытия окна",
                ))
                .child(self.theme.toggle_switch(tray, Default::default()).id("tray").cursor_pointer()
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(json!({"cmd":"tray","enabled":!tray}), w, cx);
                        cx.notify();
                    }))),
        );
        list = list.child(self.item().child(self.labels(
            "Запуск при входе и горячие клавиши",
            "Ctrl + Alt + клавиша работает, пока запущен Hub",
        )));
        let hub = json!({"name":"Hub","id":ID});
        for p in std::iter::once(&hub).chain(
            self.local["catalog"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["app"].is_object()),
        ) {
            let id = text(&p["id"]);
            let key = settings["shortcuts"][&id].as_str();
            let picking = self.local["key"] == id;
            let busy = key.is_some()
                && !c["active"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(&p["id"]));
            let mut row = self
                .item()
                .flex_wrap()
                .child(self.theme.icon(product_icon(&id)))
                .child(self.labels(
                    text(&p["name"]),
                    if picking {
                        "A–Z, 0–9   ·   Del снять   ·   Esc отменить"
                    } else if busy {
                        "Сочетание недоступно"
                    } else if id == "native.clip" {
                        "Запуск в фоне"
                    } else {
                        &id
                    },
                ));
            if id != ID && c["broken"] != true && (p["app"]["enabled"] == true || key.is_some()) {
                row = row.child(self.button(
                    format!("key-{id}"),
                    if picking {
                        "Нажмите клавишу".into()
                    } else if let Some(k) = key {
                        format!("Ctrl + Alt + {k}")
                    } else {
                        "Назначить".into()
                    },
                    picking,
                    json!({"ui":"key","id":id}),
                    cx,
                ));
            }
            if let Some(on) = c["startup"][&id].as_bool() {
                row = row.child(self.button(
                    format!("start-{id}"),
                    if on {
                        "Автозапуск вкл."
                    } else {
                        "Автозапуск выкл."
                    },
                    on,
                    core(json!({"kind":"startup","id":id,"enabled":!on})),
                    cx,
                ))
            } else {
                row = row.child(self.caption("Автозапуск недоступен"))
            }
            list = list.child(row);
        }
        list.child(self.item().child(self.caption(format!(
            "Пропущено записей SDK · {}",
            self.data["rejected"].as_u64().unwrap_or_default()
        ))))
    }
    fn display_name(&self, id: &str) -> String {
        if id == ID { return "Hub".into(); }
        self.local["catalog"].as_array().into_iter().flatten()
            .find(|app| app["id"] == id)
            .map(|app| text(&app["name"]))
            .unwrap_or_else(|| id.trim_start_matches("native.").to_owned())
    }
    fn online_panel(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.data["online"];
        let auto = self.data["preferences"]["automatic"] == true;
        let checking = s["checking"] == true;
        let queue: Vec<String> = s["queue"].as_array().into_iter().flatten().map(text).collect();
        let queued = !queue.is_empty();
        let busy = !s["downloading"].is_null() || !s["ready"].is_null()
            || !self.data["installing"].is_null() || queued;
        let count = update_count(&self.data);
        let batch = s["offers"].as_object().into_iter().flatten()
            .filter(|(id, o)| *id != ID && o["fresh"] != true && o["migration"] != true).count();
        let errors = s["issues"].as_object().is_some_and(|o| !o.is_empty());
        let summary = if queued {
            let total = s["total"].as_u64().unwrap_or_default() as usize;
            format!("Обновляем {} из {total}   ·   {}", total + 1 - queue.len().min(total), self.display_name(&queue[0]))
        } else if checking {
            "Проверяем версии на GitHub…".to_string()
        } else if count > 0 {
            format!("Доступно обновлений · {count}")
        } else if errors {
            "Часть приложений не удалось проверить".to_string()
        } else if s["checked"].is_number() {
            "Обновлений нет".to_string()
        } else {
            "Hub и приложения каталога".to_string()
        };
        let mut row = self.item().py(px(14.)).child(self.theme.icon(Icon::Download))
            .child(self.labels(summary, if queued { "Без мастеров установки, по одному" } else { "Актуальные выпуски на GitHub" }));
        if queued {
            row = row.child(self.button("stop-all", "Остановить", false, json!({"cmd":"cancel_download"}), cx));
        } else if !checking && !busy {
            if batch > 0 {
                row = row.child(self.button("update-all", "Обновить всё", true, json!({"cmd":"update_all"}), cx));
            }
            row = row.child(self.button("check", "Проверить", batch == 0, json!({"cmd":"check_updates"}), cx));
        }
        let mut pane = div().child(row).child(
            self.item().py(px(12.))
                .child(self.labels("Автопроверка", "При запуске и каждые 6 часов"))
                .child(self.theme.toggle_switch(auto, Default::default()).id("auto").cursor_pointer()
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.act(json!({"cmd":"auto_check","enabled":!auto}), w, cx);
                        cx.notify();
                    }))),
        );
        if let Some(err) = s["error"].as_str() {
            pane = pane.child(self.item().child(err.to_owned()));
        }
        if let Some(issues) = s["issues"].as_object() {
            let mut shown = std::collections::BTreeSet::new();
            for (id, err) in issues {
                let reason = text(err);
                if crate::releases::blocks_remaining_checks(&reason) {
                    if shown.insert(reason.clone()) {
                        pane = pane.child(self.item().child(reason));
                    }
                } else {
                    pane = pane.child(self.item().child(self.labels(self.display_name(id), reason)));
                }
            }
        }
        for (id, o) in s["offers"].as_object().into_iter().flatten() {
            if o["fresh"] == true && s["ready"] != *id && s["downloading"] != *id {
                continue;
            }
            let version = &o["version"];
            let ready = s["ready"] == *id;
            let downloading = s["downloading"] == *id;
            let mut row = self
                .item()
                .flex_wrap()
                .child(self.theme.icon(product_icon(id)))
                .child(self.labels(
                    if let Some(current) = self.data["versions"][id.as_str()].as_str().filter(|_| o["fresh"] != true) {
                        format!("{}   ·   {current} → {}", self.display_name(id), text(version))
                    } else if id == ID {
                        format!("Hub   ·   {} → {}", env!("CARGO_PKG_VERSION"), text(version))
                    } else {
                        format!("{}   ·   {}", self.display_name(id), text(version))
                    },
                    if self.data["installing"] == *id {
                        "Установка…".into()
                    } else if let Some(reason) = s["failures"][id.as_str()].as_str() {
                        format!("Не обновлено: {reason}")
                    } else if queued && queue.contains(id) && !downloading {
                        "В очереди".into()
                    } else if ready {
                        "SHA-256 проверен".into()
                    } else if downloading {
                        format!("Загрузка   {} %", s["percent"])
                    } else {
                        format!("{:.1} МиБ", o["size"].as_f64().unwrap_or(0.) / 1048576.)
                    },
                ));
            let (label, cmd) = if downloading {
                ("Отменить", json!({"cmd":"cancel_download"}))
            } else if ready {
                (
                    "Установить",
                    json!({"ui":"ask","migration":o["migration"],"action":{"cmd":"apply","id":id,"version":version}}),
                )
            } else {
                (
                    "Загрузить",
                    json!({"cmd":"download","id":id,"version":version}),
                )
            };
            if !queued && (!busy || ready || downloading) {
                row = row.child(self.button(format!("offer-{id}"), label, true, cmd, cx));
            }
            if ready && !queued {
                row = row.child(self.button(format!("cancel-{id}"), "Отменить", false, json!({"cmd":"cancel_download"}), cx));
            }
            pane = pane.child(row);
            if downloading {
                pane = pane.child(self.theme.progress(s["percent"].as_f64().unwrap_or_default() as f32 / 100.));
            }
        }
        pane
    }
    fn product(&self, p: &Value, grid: bool, cx: &mut Context<Self>) -> Div {
        let id = text(&p["id"]);
        let a = &p["app"];
        let installed = a.is_object();
        let enabled = a["enabled"] == true;
        let remote = &self.data["online"]["offers"][&id];
        let version = if installed {
            &self.data["versions"][&id]
        } else if remote.is_object() {
            &remote["version"]
        } else {
            &Value::Null
        };
        let badge = if installed {
            if enabled { "Установлено" } else { "Связь отключена" }
        } else if remote.is_object() {
            "Preview"
        } else if p["planned"] == true {
            "В планах"
        } else if self.data["online"]["checking"] == true {
            "Проверка…"
        } else {
            "Нет установщика"
        };
        let sub = if id == "native.flow" && enabled && self.data["flow"].is_string() {
            text(&self.data["flow"])
        } else {
            text(&p["help"])
        };
        let title = self
            .row(
                format!("detail-{id}"),
                false,
                json!({"ui":"detail","id":id}),
                cx,
            )
            .when(!grid, |d| d.flex_1())
            .w_full().min_w_0().px(px(6.)).py(px(6.))
            .child(div().size(px(36.)).flex_shrink_0().flex().items_center().justify_center()
                .rounded(px(8.)).bg(gpui_rgb(self.theme.tokens.colors.canvas))
                .child(self.theme.icon(product_icon(&id)).text_size(px(18.))))
            .child(div().flex().flex_col().flex_1().min_w_0().gap(px(2.))
                .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).truncate().child(text(&p["name"])))
                .child(self.caption(sub)));
        let mut ops = div().flex().flex_wrap().items_center().gap(px(4.));
        if self.page == "links" {
            if installed {
                ops = ops.child(self.button(
                    format!("link-{id}"),
                    if enabled {
                        "Отключить"
                    } else {
                        "Подключить"
                    },
                    !enabled,
                    json!({"cmd":"link","id":id,"enabled":!enabled}),
                    cx,
                ));
            }
        } else if enabled {
            ops = ops.child(self.button(
                format!("open-{id}"),
                "Открыть",
                false,
                json!({"cmd":"open","id":id}),
                cx,
            ));
        }
        let can_install = self.page != "links" && self.data["installing"].is_null()
            && self.data["online"]["downloading"].is_null()
            && self.data["online"]["ready"].is_null()
            && self.data["online"]["queue"].as_array().is_none_or(|q| q.is_empty());
        if can_install && remote.is_object() {
            ops = ops.child(self.button(format!("get-{id}"),
                if installed { "Обновить" } else { "Загрузить" }, true,
                json!({"ui":"download","id":id,"version":remote["version"]}), cx));
        } else if self.page != "links" && remote.is_object() && self.data["installing"].is_null()
            && self.data["online"]["queue"].as_array().is_none_or(|q| q.is_empty())
            && self.data["online"]["ready"] == id {
            // The download started here, so finish it here instead of on the Updates page.
            ops = ops.child(self.button(format!("apply-{id}"),
                if installed { "Обновить" } else { "Установить" }, true,
                json!({"ui":"ask","migration":remote["migration"],"action":{"cmd":"apply","id":id,"version":remote["version"]}}), cx));
        }
        let note = if self.data["installing"] == id {
            "Идёт установка".into()
        } else if self.data["online"]["downloading"] == id {
            format!("Загрузка   {} %", self.data["online"]["percent"])
        } else {
            if version.is_string() { format!("{badge}  {}", text(version)) } else { badge.into() }
        };
        let card = div()
            .p(px(10.)).w_full().bg(gpui_rgb(self.theme.tokens.colors.paper))
            .min_w_0()
            .border_1()
            .border_color(gpui_rgb(self.theme.tokens.colors.rule))
            .rounded(px(8.))
            .child(
                div()
                    .flex()
                    .when(grid, |s| s.flex_col())
                    .gap(px(8.))
                    .child(title)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .justify_between()
                            .gap(px(6.))
                            .min_h(px(30.)).px(px(6.))
                            .child(self.caption(note))
                            .child(ops),
                    ),
            );
        card
    }

    fn overlay(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        let c = self.theme.tokens.colors;
        let confirm = &self.local["confirm"];
        let asking = !confirm.is_null();
        let id = if asking { confirm["id"].as_str()? } else { self.local["detail"].as_str()? };
        let product = self.local["catalog"].as_array()?.iter().find(|p| p["id"] == id);
        let empty = Value::Null;
        let p = product.unwrap_or(&empty);
        let a = &p["app"];
        let installed = a.is_object() || id == ID;
        let enabled = a["enabled"] == true;
        let name = self.display_name(id);
        let offer = &self.data["online"]["offers"][id];
        let version = if asking && confirm["version"].is_string() {
            text(&confirm["version"])
        } else if installed {
            text(&self.data["versions"][id])
        } else if offer.is_object() {
            text(&offer["version"])
        } else { String::new() };
        let heading = if asking {
            if installed { format!("Обновить {name}?") } else { format!("Установить {name}?") }
        } else { name };
        let subtitle = if version.is_empty() { text(&p["help"]) }
            else if asking && confirm["cmd"] == "apply" { format!("Версия {version}  ·  SHA-256 проверен") }
            else { format!("{}  ·  {version}", text(&p["help"])) };
        let message = if !asking {
            text(&p["about"])
        } else if self.local["migration"] == true {
            "Path Rebuilt установится отдельно. Перед запуском мастера закройте обе версии Path.".into()
        } else if id == ID {
            "Hub закроется и запустит мастер обновления. Остальные приложения останутся на месте.".into()
        } else if installed {
            "Сохраните работу и закройте приложение, в том числе в трее. Затем запустите мастер обновления.".into()
        } else {
            "Откроется мастер установки. Остальные приложения из каталога установлены не будут.".into()
        };
        let mut body = div().flex().flex_col().gap(px(16.)).p(px(22.))
            .child(div().flex().items_center().gap(px(12.))
                .child(div().size(px(44.)).rounded(px(8.)).flex_shrink_0().flex().items_center().justify_center()
                    .bg(gpui_rgb(c.canvas)).child(self.theme.icon(product_icon(id)).text_size(px(20.))))
                .child(div().flex().flex_col().flex_1().min_w_0().gap(px(3.))
                    .child(self.heading(heading).text_size(px(19.)).truncate())
                    .child(self.caption(subtitle))))
            .child(div().text_size(px(14.)).child(message));
        if !asking && installed {
            let mut more = div().flex().flex_wrap().gap(px(6.));
            if installed {
                more = more.child(self.button(
                    format!("folder-{id}"),
                    "Папка",
                    false,
                    json!({"cmd":"folder","id":id}),
                    cx,
                ));
            }
            if enabled {
                for action in a["actions"].as_array().into_iter().flatten() {
                    match action.as_str() {
                        Some("srez.capture.open") => {
                            more = more
                                .child(self.button(
                                    "capture",
                                    "Снимок",
                                    false,
                                    json!({"cmd":"capture"}),
                                    cx,
                                ))
                                .child(self.button(
                                    "settings",
                                    "Настройки",
                                    false,
                                    json!({"cmd":"settings"}),
                                    cx,
                                ));
                        }
                        Some("clip.history.pause") => {
                            for (pause, l) in [(true, "Пауза"), (false, "Возобновить")]
                            {
                                more = more.child(self.button(
                                    format!("pause-{pause}"),
                                    l,
                                    false,
                                    json!({"cmd":"pause","paused":pause}),
                                    cx,
                                ));
                            }
                        }
                        _ => {}
                    }
                }
            }

            more = more.child(self.button("modal-link", if enabled { "Отключить связь" } else { "Включить связь" },
                false, json!({"cmd":"link","id":id,"enabled":!enabled}), cx));
            body = body.child(more);
        }
        let mut actions = div().flex().justify_end().items_center().gap(px(8.)).px(px(20.)).py(px(14.))
            .border_t_1().border_color(gpui_rgb(c.rule)).bg(gpui_rgb(c.canvas))
            .child(self.button("dismiss", if asking { "Отмена" } else { "Закрыть" }, false, json!({"ui":"dismiss"}), cx));
        if asking {
            actions = actions.child(self.button("accept", if installed { "Обновить" } else { "Установить" },
                true, json!({"ui":"accept"}), cx));
        } else if offer.is_object() && self.data["online"]["ready"].is_null() && self.data["online"]["downloading"].is_null() {
            actions = actions.child(self.button("download-selected", "Загрузить", true,
                json!({"ui":"download","id":id,"version":offer["version"]}), cx));
        } else if enabled {
            actions = actions.child(self.button("open-selected", "Открыть", true, json!({"cmd":"open","id":id}), cx));
        }
        let dialog = div().id("hub-dialog").w(px(432.)).bg(gpui_rgb(c.paper))
            .border_1().border_color(gpui_rgb(c.edge)).rounded(px(12.)).overflow_hidden()
            .occlude().on_click(|_, _, cx| cx.stop_propagation())
            .child(body).child(actions);
        Some(div().id("hub-overlay").absolute().inset_0().occlude()
            .flex().items_center().justify_center().bg(gpui::rgba(0x00000066))
            .on_click(cx.listener(|this, _, w, cx| {
                this.act(json!({"ui":"dismiss"}), w, cx);
                cx.notify();
            }))
            .child(dialog))
    }
    pub(crate) fn draw(
        &mut self,
        shell: Div,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = f32::from(w.bounds().size.width);
        let rail = if width < 1040. { 152. } else { 190. };
        let c = self.theme.tokens.colors;
        let mut nav = div()
            .w(px(rail))
            .flex_shrink_0()
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().items_center().h(px(48.)).px(px(12.)).gap(px(6.))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_size(px(20.)).child("native."))
                .child(div().text_color(gpui_rgb(c.muted)).text_size(px(15.)).child("Hub")));
        let mut title = "Приложения";
        for (page, label, icon) in [
            ("main", "Каталог", Icon::Home),
            ("installed", "Установлено", Icon::View),
            ("links", "Связи", Icon::Share),
            ("updates", "Обновления", Icon::Download),
            ("core", "Настройки", Icon::Settings),
        ] {
            if self.page == page {
                title = label
            }
            nav = nav.child(
                self.row(
                    page,
                    self.page == page,
                    json!({"ui":"page","page":page}),
                    cx,
                )
                .h(px(40.)).py(px(0.)).px(px(5.)).gap(px(8.))
                .child(div().w(px(3.)).h(px(16.)).rounded(px(2.))
                    .when(self.page == page, |d| d.bg(gpui_rgb(c.action))))
                .child(self.theme.icon(icon))
                .child(div().whitespace_nowrap().child(label)),
            );
        }
        nav = nav.child(div().flex_1()).child(self.button(
            "manage",
            "Приложения ОС",
            false,
            json!({"cmd":"installed_apps"}),
            cx,
        ));
        let prefs = &self.data["preferences"];
        let list = prefs["list"] == true;
        let alpha = prefs["alphabetical"] == true;
        let mut head = self.theme.toolbar().h(px(62.)).flex_shrink_0().px(px(16.)).gap(px(12.))
            .child(self.heading(title).text_size(px(20.)).flex_shrink_0());
        if !matches!(self.page.as_str(), "core" | "updates") {
            head = head.child(self.filter().bg(gpui_rgb(c.canvas)).border_color(gpui_rgb(c.rule)));
            if matches!(self.page.as_str(), "main" | "installed") {
                head = head
                    .child(self.button(
                        "view",
                        if list { "Сетка" } else { "Список" },
                        false,
                        json!({"cmd":"preferences","list":!list,"alphabetical":alpha}),
                        cx,
                    ))
                    .child(self.button(
                        "sort",
                        "А–Я",
                        alpha,
                        json!({"cmd":"preferences","list":list,"alphabetical":!alpha}),
                        cx,
                    ));
            }
        }
        let mut pane = self.panel().p(px(12.)).when(matches!(self.page.as_str(), "main" | "installed"),
            |d| d.bg(gpui_rgb(c.canvas)));
        if self.page == "core" {
            pane = pane.child(self.settings(cx));
        } else {
            if self.page == "updates" {
                pane = pane.child(self.online_panel(cx));
            }
            let q = self.search.to_lowercase();
            let mut plans = Vec::new();
            let cols = if list || !matches!(self.page.as_str(), "main" | "installed") {
                1
            } else {
                columns(width, rail)
            };
            let mut visible = Vec::new();
            for p in self.local["catalog"].as_array().into_iter().flatten() {
                let id = text(&p["id"]);
                if matches!(self.page.as_str(), "links" | "installed") && !p["app"].is_object() {
                    continue;
                }
                if self.page == "updates" {
                    continue;
                }
                let hay = format!(
                    "{} {} {} {} {}",
                    id, p["name"], p["help"], p["tags"], p["group"]
                )
                .to_lowercase();
                if q.split_whitespace().all(|w| hay.contains(w)) {
                    if p["planned"] == true && !p["app"].is_object() && q.trim().is_empty() {
                        plans.push(text(&p["name"]));
                    } else {
                        visible.push(p)
                    }
                }
            }
            if visible.is_empty() && self.page != "updates" {
                let message = if !q.is_empty() { "Ничего не найдено" }
                    else if matches!(self.page.as_str(), "links" | "installed") { "Сначала установите приложение из каталога" }
                    else { "Загрузка каталога…" };
                pane = pane.child(div().p(px(20.)).child(self.caption(message)));
            } else if self.page == "updates" && !visible.is_empty() {
                pane = pane.child(self.item().child(self.heading("Обновления из комплекта")));
            }
            for chunk in visible.chunks(cols) {
                let mut row = div().flex().w_full().gap(px(8.)).pb(px(8.));
                for p in chunk {
                    row = row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.product(p, cols > 1, cx)),
                    )
                }
                for _ in chunk.len()..cols {
                    row = row.child(div().flex_1())
                }
                pane = pane.child(row);
            }
            if !plans.is_empty() {
                pane = pane.child(div().px(px(6.)).py(px(10.)).child(self.caption(format!("В планах    {}", plans.join("   ·   ")))));
            }
        }
        shell.relative()
            .child(
                div().flex().flex_1().min_h_0().child(nav).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .border_l_1().border_color(gpui_rgb(c.rule))
                        .child(head)
                        .child(pane),
                ),
            )
            .child(self.theme.status_bar(
                if self.data["status"].as_str().is_some_and(|s| !s.is_empty()) {
                    text(&self.data["status"])
                } else if self.data["online"]["checking"] == true {
                    "Проверка обновлений…".to_string()
                } else {
                    let updates = update_count(&self.data);
                    if updates > 0 { format!("Доступно обновлений · {updates}") }
                    else { "Windows 11   ·   Preview".to_string() }
                },
                concat!("Hub   ", env!("CARGO_PKG_VERSION")),
            ))
            .children(self.overlay(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_updates_and_ignore_new_installs() {
        let mut data = json!({"online":{"offers":{"native.pack":{"fresh":true}}}});
        assert_eq!(update_count(&data), 0);
        data["online"]["offers"]["native.clip"] = json!({"fresh":false});
        data["online"]["offers"]["native.hub"] = json!({"fresh":false});
        assert_eq!(update_count(&data), 2);
    }
    #[test]
    fn fits_small_work_areas_and_preserves_a_readable_grid() {
        assert_eq!(fit_window(1024., 720.), (976., 644.));
        assert_eq!(columns(976., 152.), 3);
        assert_eq!(columns(600., 152.), 1);
        assert_eq!(columns(820., 152.), 2);
    }
    #[test]
    fn public_checks_work_without_a_login_and_respect_opt_out() {
        assert!(Preferences::default().automatic);
        let p: Preferences = serde_json::from_str(r#"{"list":false,"alphabetical":true,"automatic":false}"#).unwrap();
        assert!(!p.tray && !Preferences::default().tray);
        assert!(!p.automatic);
        let online = online::Online::new(std::env::temp_dir().join("hub-update-tests"));
        assert!(online.due());
    }
}
