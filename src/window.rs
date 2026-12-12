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
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Preferences {
    list: bool,
    alphabetical: bool,
    #[serde(default)]
    automatic: bool,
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
        (1080., 752.),
        (640., 445.),
        false,
        "Поиск по каталогу",
        Box::new(move |target| {
            let (send, events) = mpsc::sync_channel::<Command>(32);
            let (publish, updates) = async_channel::bounded::<Value>(8);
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
                        Ok(cmd @ (Command::Preferences { .. } | Command::AutoCheck { .. })) => {
                            match cmd {
                                Command::Preferences { list, alphabetical } => {
                                    preferences.list = list;
                                    preferences.alphabetical = alphabetical
                                }
                                Command::AutoCheck { enabled } => preferences.automatic = enabled,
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
                        Ok(cmd @ (Command::Connect | Command::Disconnect)) => {
                            if online.pending() {
                                status = "Сначала заверши текущее действие"
                            } else {
                                status = if matches!(cmd, Command::Connect) {
                                    account::connect(target as HWND)
                                } else if account::forget() {
                                    "Доступ GitHub удалён из Windows"
                                } else {
                                    "Не удалось отключить GitHub"
                                };
                                online.credentials_changed();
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
                        Ok(Command::CancelDownload) => {
                            online.cancel();
                            true
                        }
                        Ok(Command::Apply { id, version }) => {
                            if active.is_none() {
                                match online.launch(&catalog, &id, &version) {
                                    Ok(child) => {
                                        if id == ID {
                                            unsafe {
                                                PostMessageW(target as HWND, WM_CLOSE, 0, 0);
                                            }
                                        }
                                        active = Some((id, child));
                                    }
                                    Err(msg) => status = msg,
                                }
                            }
                            true
                        }
                        Ok(Command::Install { id }) => {
                            if active.is_some() || online.transferring() {
                                status = "Заверши текущую установку";
                            } else {
                                match packages::start(&catalog, &id) {
                                    Ok(child) => active = Some((id, child)),
                                    Err(e) => {
                                        status = match e.kind() {
                                            io::ErrorKind::AlreadyExists => {
                                                "Обновление не подходит для установленной версии."
                                            }
                                            io::ErrorKind::InvalidData => {
                                                "Файл изменён. Распакуй комплект заново."
                                            }
                                            io::ErrorKind::NotFound => {
                                                "Установщик отсутствует в комплекте."
                                            }
                                            _ => "Не удалось запустить установщик.",
                                        }
                                    }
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
                                status = if result.is_ok_and(|s| s.is_some_and(|x| x.success())) {
                                    "Мастер завершил работу"
                                } else {
                                    "Установка отменена или прервана"
                                };
                                active = None;
                                online.finished();
                                refresh = true;
                            }
                        }
                    }
                    if online.poll(&catalog) {
                        refresh = true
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
                    let packages = packages::inventory(apps, &versions);
                    previous = current;
                    let payload = serde_json::json!({"core":core.state(apps),"online":online.state(),"preferences":preferences,"apps":apps,"manifests":snapshot.manifests,"rejected":snapshot.rejected,"flow":previous,"status":status,"versions":versions,"packages":packages,"installing":active.as_ref().map(|(id,_)|id)});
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
    pub(crate) fn receive(&mut self, update: Value, _: &mut Window, _: &mut Context<Self>) {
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
            Some("page") => {
                self.page = text(&a["page"]);
                self.local["detail"] = Value::Null;
                self.local["key"] = Value::Null;
                self.local["confirm"] = Value::Null;
                self.reset(w, cx);
                if self.page == "core" {
                    w.focus(&self.focus, cx);
                }
            }
            Some("detail") => {
                self.local["detail"] = if self.local["detail"] == a["id"] {
                    Value::Null
                } else {
                    a["id"].clone()
                }
            }
            Some("key") => {
                self.local["key"] = a["id"].clone();
                w.focus(&self.focus, cx);
            }
            Some("ask") => {
                self.local["confirm"] = a["action"].clone();
                self.local["migration"] = a["migration"].clone();
                self.scroll.set_offset(gpui::point(px(0.), px(0.)));
            }
            Some("dismiss") => self.local["confirm"] = Value::Null,
            Some("accept") => {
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
            (self.send)(json!({"cmd":"refresh"}))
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
                    .child(self.button(
                        "notifications",
                        if on {
                            "Включены"
                        } else {
                            "Выключены"
                        },
                        on,
                        core(json!({"kind":"notifications","enabled":!on})),
                        cx,
                    )),
            );
        }
        list = list.child(self.item().child(self.labels(
            "Запуск при входе и горячие клавиши",
            "Ctrl + Alt + клавиша работает, пока открыт Hub",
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
    fn online_panel(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.data["online"];
        let connected = s["connected"] == true;
        let mut row = self.item().flex_wrap().child(self.labels(
            "GitHub Releases",
            if connected {
                "Подключено"
            } else {
                "Для закрытых выпусков нужен токен с доступом Contents · Read-only"
            },
        ));
        row = row.child(self.button(
            "connect",
            if connected {
                "Заменить токен"
            } else {
                "Подключить"
            },
            !connected,
            json!({"cmd":"connect"}),
            cx,
        ));
        if connected {
            row = row.child(self.button(
                "disconnect",
                "Отключить",
                false,
                json!({"ui":"ask","action":{"cmd":"disconnect"}}),
                cx,
            ))
        }
        let mut pane = div().child(row);
        if connected {
            let auto = self.data["preferences"]["automatic"] == true;
            pane = pane.child(
                self.item()
                    .flex_wrap()
                    .child(self.labels(
                        "При запуске и каждые 6 часов",
                        "Установка только с подтверждением",
                    ))
                    .child(self.button(
                        "auto",
                        if auto {
                            "Включено"
                        } else {
                            "Выключено"
                        },
                        auto,
                        json!({"cmd":"auto_check","enabled":!auto}),
                        cx,
                    ))
                    .child(self.button(
                        "check",
                        if s["checking"] == true {
                            "Проверка…"
                        } else {
                            "Проверить"
                        },
                        false,
                        json!({"cmd":"check_updates"}),
                        cx,
                    )),
            );
        }
        if s["error"] == true || s["error"].is_string() {
            pane = pane.child(
                self.item()
                    .child("Не удалось проверить выпуски. Проверьте подключение и доступ."),
            )
        }
        if let Some(issues) = s["issues"].as_object() {
            for (id, err) in issues {
                pane = pane.child(self.item().child(self.labels(id.clone(), text(err))))
            }
        }
        for (id, o) in s["offers"].as_object().into_iter().flatten() {
            let version = &o["version"];
            let ready = s["ready"] == *id;
            let downloading = s["downloading"] == *id;
            let mut row = self
                .item()
                .flex_wrap()
                .child(self.theme.icon(product_icon(id)))
                .child(self.labels(
                    format!("{}   ·   {}", id, text(version)),
                    if ready {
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
            row = row.child(self.button(format!("offer-{id}"), label, true, cmd, cx));
            pane = pane.child(row);
        }
        pane.child(self.item().child(self.heading("Локальные пакеты")))
    }
    fn product(&self, p: &Value, grid: bool, cx: &mut Context<Self>) -> Div {
        let id = text(&p["id"]);
        let a = &p["app"];
        let installed = a.is_object();
        let enabled = a["enabled"] == true;
        let pkg = &self.data["packages"][&id];
        let details = self.local["detail"] == id;
        let version = if installed {
            &self.data["versions"][&id]
        } else {
            &pkg["version"]
        };
        let badge = if installed {
            if enabled {
                "Установлено"
            } else {
                "Связь отключена"
            }
        } else if pkg["available"] == true {
            "Доступно"
        } else if p["planned"] == true {
            "В планах"
        } else {
            "Нет пакета"
        };
        let sub = if id == "native.flow" && enabled && self.data["flow"].is_string() {
            text(&self.data["flow"])
        } else {
            text(&p["help"])
        };
        let title = self
            .row(
                format!("detail-{id}"),
                details,
                json!({"ui":"detail","id":id}),
                cx,
            )
            .flex_1()
            .min_w_0()
            .child(self.theme.icon(product_icon(&id)))
            .child(self.labels(text(&p["name"]), sub));
        let mut ops = div().flex().flex_wrap().items_center().gap(px(4.));
        if self.page == "links" || details {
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
        if self.page != "links"
            && pkg["usable"] == true
            && self.data["installing"].is_null()
            && self.data["online"]["downloading"].is_null()
        {
            ops = ops.child(self.button(
                format!("install-{id}"),
                if installed {
                    "Обновить"
                } else {
                    "Установить"
                },
                true,
                json!({"ui":"ask","action":{"cmd":"install","id":id}}),
                cx,
            ))
        }
        let note = if self.data["installing"] == id {
            "Идёт установка".into()
        } else {
            format!("{badge}  {}", text(version))
        };
        let mut card = div()
            .p(px(8.))
            .min_w_0()
            .border_1()
            .border_color(gpui_rgb(self.theme.tokens.colors.rule))
            .rounded(px(9.))
            .child(
                div()
                    .flex()
                    .when(grid, |s| s.flex_col())
                    .gap(px(4.))
                    .child(title)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .justify_between()
                            .gap(px(6.))
                            .px(px(8.))
                            .child(self.caption(note))
                            .child(ops),
                    ),
            );
        if details {
            let mut more = div().flex().flex_wrap().gap(px(5.));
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
            card = card.child(
                div()
                    .p(px(8.))
                    .text_size(px(13.))
                    .child(text(&p["about"]))
                    .child(more)
                    .children(
                        a["actions"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|action| self.caption(text(action))),
                    ),
            );
        }
        card
    }
    pub(crate) fn draw(
        &mut self,
        shell: Div,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut nav = div()
            .w(px(177.))
            .flex_shrink_0()
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().p(px(10.)).child(self.heading("native.")));
        let mut title = "Приложения";
        for (page, label, icon) in [
            ("main", "Каталог", Icon::Home),
            ("installed", "Установлено", Icon::View),
            ("links", "Связи", Icon::Share),
            ("updates", "Обновления", Icon::Download),
            ("core", "Core", Icon::Settings),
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
                .child(self.theme.icon(icon))
                .child(label),
            );
        }
        nav = nav.child(div().flex_1()).child(self.button(
            "manage",
            "Управление в ОС",
            false,
            json!({"cmd":"installed_apps"}),
            cx,
        ));
        let prefs = &self.data["preferences"];
        let list = prefs["list"] == true;
        let alpha = prefs["alphabetical"] == true;
        let mut head = self.theme.toolbar().child(self.heading(title));
        if self.page != "core" {
            head = head.child(self.filter());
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
        let mut pane = self.panel();
        let confirm = &self.local["confirm"];
        if !confirm.is_null() {
            let label = if confirm["cmd"] == "disconnect" {
                "Удалить токен с этого компьютера?"
            } else if self.local["migration"] == true {
                "Новый Path установится отдельно. Закройте обе версии перед установкой."
            } else if confirm["id"] == ID {
                "Hub закроется после запуска мастера."
            } else {
                "Сохраните работу и закройте приложение, включая значок в трее."
            };
            pane = pane.child(
                self.item()
                    .flex_wrap()
                    .child(self.labels(
                        format!("Подтвердите действие   {}", text(&confirm["id"])),
                        label,
                    ))
                    .child(self.button("dismiss", "Назад", false, json!({"ui":"dismiss"}), cx))
                    .child(self.button("accept", "Продолжить", true, json!({"ui":"accept"}), cx)),
            );
        }
        if self.page == "core" {
            pane = pane.child(self.settings(cx));
        } else {
            if self.page == "updates" {
                pane = pane.child(self.online_panel(cx));
            }
            let q = self.search.to_lowercase();
            let width = f32::from(w.bounds().size.width);
            let cols = if list || !matches!(self.page.as_str(), "main" | "installed") {
                1
            } else {
                ((width - 195.) / 325.).floor().clamp(1., 4.) as usize
            };
            let mut visible = Vec::new();
            for p in self.local["catalog"].as_array().into_iter().flatten() {
                let id = text(&p["id"]);
                if matches!(self.page.as_str(), "links" | "installed") && !p["app"].is_object() {
                    continue;
                }
                if self.page == "updates" && self.data["packages"][&id]["available"] != true {
                    continue;
                }
                let hay = format!(
                    "{} {} {} {} {}",
                    id, p["name"], p["help"], p["tags"], p["group"]
                )
                .to_lowercase();
                if q.split_whitespace().all(|w| hay.contains(w)) {
                    visible.push(p)
                }
            }
            if visible.is_empty() {
                pane = pane.child(
                    self.item()
                        .child(self.caption("Нет подходящих компонентов")),
                )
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
        }
        shell
            .child(
                div().flex().flex_1().min_h_0().child(nav).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(head)
                        .child(pane),
                ),
            )
            .child(self.theme.status_bar(
                text(&self.data["status"]),
                concat!("Hub   ", env!("CARGO_PKG_VERSION")),
            ))
    }
}
