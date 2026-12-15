use super::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, IntoElement, KeyDownEvent, Render, SharedString,
    Subscription, Window, prelude::*,
};
use native_ui::gpui_kit::{
    Badge, Banner, Button, Command as BarCommand, CommandBar, Dialog, Frame, InputEvent,
    InputState, List, ListRow, Loading, MenuItem, NativeTheme, NavItem, Navigation, ProgressRow,
    Scroll, SettingsGroup, SettingsPage, SettingsRow, Switch, TextField, WindowSpec, group, init,
    open_window,
};
use native_ui::{Icon, Profile, ThemeMode};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use native_bridge::instance::SingleInstance;
use serde_json::{Value, json};
use std::{ptr::null, sync::mpsc, time::Duration};
use windows_sys::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    w,
};
/// True when `exe` is locked by a running process (`ERROR_SHARING_VIOLATION` = 32), not when an
/// unelevated user simply lacks write permission to `Program Files` (`ERROR_ACCESS_DENIED` = 5).
fn executable_in_use(exe: &std::path::Path) -> bool {
    match std::fs::OpenOptions::new().write(true).open(exe) {
        Ok(_) => false,
        Err(e) => e.raw_os_error() == Some(32),
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Preferences {
    list: bool,
    alphabetical: bool,
    #[serde(default = "automatic_checks")]
    automatic: bool,
    /// The one shared icon of native. in the notification area; off unless the user asks for it.
    #[serde(default)]
    tray: bool,
    /// The theme of this window only. Other applications keep their own (the user's rule).
    #[serde(default)]
    theme: native_contracts::core::Theme,
}
fn automatic_checks() -> bool { true }

impl Default for Preferences {
    fn default() -> Self {
        Self { list: false, alphabetical: false, automatic: true, tray: false, theme: Default::default() }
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
    open(
        initial_size(),
        Box::new(move |target| {
            let (send, events) = mpsc::sync_channel::<Command>(32);
            let (publish, updates) = async_channel::bounded::<Value>(8);
            let tray_send = send.clone();
            std::thread::spawn(move || {
                let mut previous = None;
                let mut active: Option<(String, std::process::Child)> = None;
                let mut removing: Option<std::path::PathBuf> = None;
                // The earlier installation that the build being installed replaces.
                let mut replacing: Option<(std::path::PathBuf, Vec<String>, std::path::PathBuf)> =
                    None;
                let mut replaced = false;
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
                let (saved_outcome, saved_old_hub) =
                    online.take_saved_outcome(env!("CARGO_PKG_VERSION"));
                let mut startup_status = saved_outcome.map(|(done, total)| {
                    if done == total {
                        "Все обновления установлены"
                    } else if done == 0 {
                        "Обновления не установлены"
                    } else {
                        "Часть обновлений не установлена"
                    }
                });
                let mut restore_hub_startup = false;
                if let Some((program, arguments, executable)) = saved_old_hub {
                    restore_hub_startup = control::hub_startup_enabled(&executable);
                    if let Ok(child) = std::process::Command::new(program).args(arguments).spawn() {
                        active = Some((ID.to_owned(), child));
                        removing = Some(executable);
                        replaced = true;
                    } else {
                        restore_hub_startup = false;
                    }
                }
                let mut core = control::Control::default();
                core.sync(&catalog);
                // Earlier versions kept this choice in Core, and Path, Flow, Run, Clip and Srez
                // followed it. Take it over once and hand those applications back to Windows.
                let shared = core.theme();
                if shared != Default::default() {
                    // Hub's copy is written first: a failed or interrupted start must not lose it.
                    let kept = preferences.theme != Default::default() || {
                        preferences.theme = shared;
                        // Unsaved, the window still wears it, and the next start tries again.
                        std::fs::create_dir_all(prefs_path.parent().unwrap())
                            .and_then(|_| {
                                std::fs::write(&prefs_path, serde_json::to_vec(&preferences)?)
                            })
                            .is_ok()
                    };
                    if kept {
                        let _ = core.change(
                            &catalog,
                            control::Change::Appearance { theme: Default::default() },
                        );
                    }
                }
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
                    let mut status = startup_status.take().unwrap_or("");
                    let mut refresh = !status.is_empty()
                        || match events.recv_timeout(delay) {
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
                        | Command::Tray { .. }
                        | Command::Theme { .. })) => {
                            match cmd {
                                Command::Preferences { list, alphabetical } => {
                                    preferences.list = list;
                                    preferences.alphabetical = alphabetical
                                }
                                Command::AutoCheck { enabled } => preferences.automatic = enabled,
                                Command::Theme { theme } => preferences.theme = theme,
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
                                let current = subscription.current();
                                let old = current.apps.iter().find(|app| app.id == id).and_then(
                                    |app| {
                                        let (program, arguments) = crate::versions::former(app)?;
                                        Some((program, arguments, app.executable.clone()))
                                    },
                                );
                                // Its uninstaller does not close it, and it must not outlive
                                // the new build.
                                let busy = old.as_ref().is_some_and(|(.., exe)| {
                                    executable_in_use(exe)
                                });
                                if busy {
                                    status = "Сначала закрой приложение, в том числе в трее"
                                } else {
                                    if id == ID {
                                        online.save_hub_cleanup(&version);
                                    }
                                    match online.launch(&catalog, &id, &version, false) {
                                        Ok(child) => {
                                            replacing = old;
                                            if id == ID {
                                                crate::tray::quit(target as isize);
                                            }
                                            active = Some((id, child));
                                        }
                                        Err(msg) => status = msg,
                                    }
                                }
                            }
                            true
                        }
                        Ok(Command::Remove { id }) => {
                            if active.is_some() || online.busy() {
                                status = "Сначала заверши текущее действие"
                            } else {
                                let current = subscription.current();
                                let app = current.apps.iter().find(|app| app.id == id);
                                let found = app.and_then(crate::versions::uninstaller);
                                let executable = app.map(|app| app.executable.clone());
                                // Earlier wizards (Inno Setup, NSIS) do not close a running program:
                                // they would drop its entry in Windows and leave the program behind.
                                // A running program's file cannot be opened for writing.
                                let busy = found.as_ref().is_some_and(|(_, arguments)| {
                                    !arguments.iter().any(|a| a == "/silent")
                                        && executable.as_ref().is_some_and(|exe| executable_in_use(exe))
                                });
                                match found.filter(|_| !busy).map(|(program, arguments)| {
                                    std::process::Command::new(program).args(arguments).spawn()
                                }) {
                                    _ if busy => {
                                        status = "Сначала закрой приложение, в том числе в трее"
                                    }
                                    Some(Ok(child)) => {
                                        active = Some((id, child));
                                        removing = executable;
                                        status = "";
                                    }
                                    Some(Err(_)) => status = "Не удалось запустить удаление",
                                    None => {
                                        status = "Это приложение удаляется через «Приложения Windows»"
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
                    if let Some((active_id, child)) = &mut active {
                        match child.try_wait() {
                            Ok(None) => {}
                            result => {
                                let ok = result.is_ok_and(|s| s.is_some_and(|x| x.success()));
                                if let Some(executable) = removing.take() {
                                    // Gone means gone: a program left on the disk is not removed.
                                    let gone = ok && !executable.exists();
                                    if gone {
                                        clear_stale_registration(active_id, &executable);
                                    }
                                    let was_replaced = std::mem::take(&mut replaced);
                                    if std::mem::take(&mut restore_hub_startup) && gone {
                                        control::enable_own_startup();
                                    }
                                    if was_replaced && online.queued() {
                                        online.installed(gone);
                                    } else {
                                        if gone && !online.pending() {
                                            if preferences.automatic {
                                                online.check(&catalog);
                                            } else {
                                                online.mark_stale();
                                            }
                                        }
                                        status = match (was_replaced, gone) {
                                            (false, true) => "Приложение удалено",
                                            (false, false) => {
                                                "Удаление не завершилось. Закрой приложение и повтори."
                                            }
                                            (true, true) => "Установлена актуальная сборка, прежняя удалена",
                                            (true, false) => {
                                                "Актуальная сборка установлена. Прежнюю удали в «Приложениях» Windows."
                                            }
                                        };
                                    }
                                    active = None;
                                    refresh = true;
                                } else {
                                if !online.queued() {
                                    status = if ok {
                                        "Мастер завершил работу"
                                    } else {
                                        "Установка отменена или прервана"
                                    };
                                }
                                let id = active.take().map(|(id, _)| id).unwrap_or_default();
                                refresh = true;
                                if let Some((program, arguments, executable)) = replacing
                                    .take()
                                    .filter(|(.., old_exe)| {
                                        ok && crate::versions::target(&catalog, &id).is_some_and(
                                            |t| {
                                                matches!(
                                                    t.channel,
                                                    crate::releases::Channel::Preview
                                                        | crate::releases::Channel::Rebuilt
                                                )
                                            },
                                        ) && catalog.find(&id).is_some_and(|new_app| {
                                            new_app
                                                .executable
                                                .parent()
                                                .zip(old_exe.parent())
                                                .is_some_and(|(a, b)| {
                                                    match (
                                                        std::fs::canonicalize(a),
                                                        std::fs::canonicalize(b),
                                                    ) {
                                                        (Ok(a), Ok(b)) => a != b,
                                                        _ => !a
                                                            .to_string_lossy()
                                                            .eq_ignore_ascii_case(
                                                                &b.to_string_lossy(),
                                                            ),
                                                    }
                                                })
                                        })
                                    })
                                {
                                    match std::process::Command::new(program).args(arguments).spawn()
                                    {
                                        Ok(child) => {
                                            active = Some((id, child));
                                            removing = Some(executable);
                                            replaced = true;
                                            status = "";
                                        }
                                        Err(_) => {
                                            if online.queued() {
                                                online.installed(false);
                                            } else {
                                                status = "Актуальная сборка установлена. Прежнюю удали в «Приложениях» Windows."
                                            }
                                        }
                                    }
                                } else {
                                    online.installed(ok);
                                }
                                }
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
                        if let Some((id, child, old)) = online.step(&catalog) {
                            replacing = old;
                            if id == ID {
                                crate::tray::quit(target as isize);
                            }
                            active = Some((id, child));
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
                    let removable: Vec<_> = apps
                        .iter()
                        .filter(|app| crate::versions::uninstaller(app).is_some())
                        .map(|app| &app.id)
                        .collect();
                    let payload = serde_json::json!({"removable":removable,"removing":removing.is_some(),"core":core.state(apps),"online":online.state(),"preferences":preferences,"apps":apps,"manifests":snapshot.manifests,"rejected":snapshot.rejected,"flow":previous,"status":status,"versions":versions,"installing":active.as_ref().map(|(id,_)|id)});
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

fn product_icon(id: &str) -> Icon {
    match id {
        "native.hub" => Icon::Home,
        "native.disk" => Icon::DataPie,
        "native.path" => Icon::Folder,
        "native.srez" => Icon::Cut,
        "native.clip" => Icon::ClipboardPaste,
        "native.flow" => Icon::ArrowSwap,
        "native.pack" => Icon::Archive,
        "native.run" => Icon::Play,
        "native.find" => Icon::Search,
        "native.peek" => Icon::Eye,
        "native.note" => Icon::Edit,
        "native.clean" => Icon::Delete,
        "native.dock" => Icon::Pin,
        _ => Icon::Grid,
    }
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}
fn core(change: Value) -> Value {
    json!({"cmd":"core","change":change})
}
use super::catalog::products;

type SendAction = Box<dyn Fn(Value)>;
type Updates = async_channel::Receiver<Value>;
type Start = Box<dyn FnOnce(usize) -> (SendAction, Updates)>;

/// The pages of the sidebar; Settings lives in its footer.
const PAGES: [(&str, &str, Icon); 4] = [
    ("main", "Каталог", Icon::Home),
    ("installed", "Установлено", Icon::Checkmark),
    ("links", "Связи", Icon::Link),
    ("updates", "Обновления", Icon::ArrowDownload),
];

/// The Hub window. Workers publish state over channels; render() does no IO.
pub(crate) struct Desktop {
    data: Value,
    local: Value,
    query: Entity<InputState>,
    page: String,
    search: String,
    section: usize,
    selected: Vec<usize>,
    send: SendAction,
    hwnd: usize,
    _subscription: Subscription,
}

fn open(size: (f32, f32), start: Start) {
    gpui_platform::application().run(move |cx: &mut App| {
        init(Profile::DEFAULT, cx);
        open_window(
            WindowSpec::new("native. / Hub", size.0, size.1).min_size(600., 414.),
            cx,
            move |w, cx| Desktop::new(start, w, cx),
        );
    });
}

/// A row of a catalog page: the row, the commands of its buttons, the entries of its menu.
type Product = (ListRow, Vec<Value>, Vec<(&'static str, Icon, Value)>);

impl Desktop {
    fn new(start: Start, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let hwnd = match HasWindowHandle::window_handle(w)
            .expect("native window handle")
            .as_raw()
        {
            RawWindowHandle::Win32(win) => win.hwnd.get() as usize,
            _ => unreachable!(),
        };
        let query = cx.new(|cx| InputState::new("Поиск по каталогу", cx));
        query.update(cx, |v, cx| v.focus(w, cx));
        let subscription = cx.subscribe(&query, |this: &mut Self, q, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.search = q.read(cx).value().to_string();
                this.selected.clear();
                cx.notify();
            }
        });
        let (send, events) = start(hwnd);
        cx.spawn_in(w, async move |view, cx| {
            while let Ok(update) = events.recv().await {
                if view
                    .update_in(cx, |this, w, cx| {
                        this.receive(update, w, cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            data: json!({}),
            local: json!({}),
            query,
            page: "main".into(),
            search: String::new(),
            section: 0,
            selected: Vec::new(),
            send,
            hwnd,
            _subscription: subscription,
        }
    }
    fn receive(&mut self, update: Value, w: &mut Window, cx: &mut Context<Self>) {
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
        // Hub's own theme: it is kept in Hub's preferences and no other application reads it.
        let mode = match update["preferences"]["theme"].as_str() {
            Some("light") => ThemeMode::Light,
            Some("dark") => ThemeMode::Dark,
            _ => ThemeMode::System,
        };
        let mut profile = NativeTheme::get(cx).profile;
        if profile.mode != mode {
            profile.mode = mode;
            NativeTheme::set_profile(profile, cx);
        }
        self.local["catalog"] = Value::Array(products(&update));
        self.data = update;
    }
    fn act(&mut self, a: Value, w: &mut Window, cx: &mut Context<Self>) {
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
                self.clear_search(w, cx);
                // The search field leaves the window with the page; the frame takes the keys.
                if !self.searchable() && self.query.read(cx).is_focused(w) {
                    w.blur(cx);
                }
            }
            Some("detail") => self.local["detail"] = a["id"].clone(),
            Some("key") => self.local["key"] = a["id"].clone(),
            Some("ask") => {
                self.local["confirm"] = a["action"].clone();
                self.local["migration"] = a["migration"].clone();
            }
            Some("dismiss") => {
                if self.local["confirm"].is_null() {
                    self.local["detail"] = Value::Null;
                } else {
                    self.local["confirm"] = Value::Null;
                }
            }
            Some("accept") => {
                self.local["detail"] = Value::Null;
                let cmd = self.local["confirm"].take();
                if !cmd.is_null() {
                    (self.send)(cmd)
                }
            }
            None => {
                // Sorting moves the rows, and the selection is kept by row number.
                if a["cmd"] == "preferences" {
                    self.selected.clear();
                }
                (self.send)(a)
            }
            _ => {}
        }
    }
    fn clear_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.search.clear();
        self.selected.clear();
        self.query.update(cx, |v, cx| v.set_value("", w, cx));
    }
    fn searchable(&self) -> bool {
        !matches!(self.page.as_str(), "core" | "updates")
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = e.keystroke.key.as_str();
        if e.keystroke.modifiers.control && k == "f" && self.searchable() {
            self.query.update(cx, |q, cx| q.focus(w, cx));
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
            self.clear_search(w, cx)
        } else if k == "f5" {
            (self.send)(
                json!({"cmd":if self.page == "updates" { "check_updates" } else { "refresh" }}),
            )
        }
    }
    /// A handler that performs `action`.
    fn on(
        action: Value,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &ClickEvent, w, cx| {
            this.act(action.clone(), w, cx);
            cx.notify();
        })
    }
    fn button(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        action: Value,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id.into(), label).on_click(Self::on(action, cx))
    }
    fn display_name(&self, id: &str) -> String {
        if id == ID {
            return "Hub".into();
        }
        self.local["catalog"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|app| app["id"] == id)
            .map(|app| text(&app["name"]))
            .unwrap_or_else(|| id.trim_start_matches("native.").to_owned())
    }
    fn settings(&self, cx: &mut Context<Self>) -> SettingsPage {
        let c = &self.data["core"];
        let settings = &c["settings"];
        let prefs = &settings["shared"];
        let broken = c["broken"] == true;
        let page = SettingsPage::new(
            "settings",
            vec![
                NavItem::new(Icon::Options, "Общие"),
                NavItem::new(Icon::Keyboard, "Запуск и клавиши"),
            ],
            self.section,
            if self.section == 0 {
                "Общие"
            } else {
                "Запуск и клавиши"
            },
        )
        .on_section(cx.listener(|this, section: &usize, _, cx| {
            this.section = *section;
            this.local["key"] = Value::Null;
            cx.notify();
        }));
        if self.section == 0 {
            let own = self.data["preferences"]["theme"].as_str().unwrap_or("system");
            let mut look = SettingsGroup::new("Оформление").row(
                SettingsRow::new("Тема")
                    .icon(Icon::PaintBrush)
                    .description("Только для Hub")
                    .control(group(
                        [
                            ("system", "Как в Windows"),
                            ("light", "Светлая"),
                            ("dark", "Тёмная"),
                        ]
                        .map(|(theme, label)| {
                            Self::button(theme, label, json!({"cmd":"theme","theme":theme}), cx)
                                .selected(own == theme)
                        }),
                        cx,
                    )),
            );
            if broken {
                look = look.row(
                    Banner::new(
                        "core-broken",
                        "Не удаётся прочитать профиль Core. Настройки сохранены.",
                    )
                    .error(),
                );
            } else {
                let on = prefs["notifications"] == true;
                look = look
                    .row(
                        SettingsRow::new("Уведомления")
                            .icon(Icon::Alert)
                            .description("Сообщения о выполненных действиях")
                            .control(Switch::new("notifications", on).on_toggle(cx.listener(
                                |this, on: &bool, w, cx| {
                                    this.act(
                                        core(json!({"kind":"notifications","enabled":on})),
                                        w,
                                        cx,
                                    );
                                    cx.notify();
                                },
                            ))),
                    );
            }
            let tray = self.data["preferences"]["tray"] == true;
            page.group(look).group(
                SettingsGroup::new("Hub")
                    .row(
                        SettingsRow::new("Значок native. в области уведомлений")
                            .icon(Icon::Pin)
                            .description(
                                "Один значок на все приложения. Hub остаётся в фоне после закрытия окна",
                            )
                            .control(Switch::new("tray", tray).on_toggle(cx.listener(
                                |this, on: &bool, w, cx| {
                                    this.act(json!({"cmd":"tray","enabled":on}), w, cx);
                                    cx.notify();
                                },
                            ))),
                    )
                    .row(
                        SettingsRow::new("Пропущено записей SDK")
                            .icon(Icon::Info)
                            .description("Манифесты приложений, которые Hub не смог прочитать")
                            .control(Badge::new(
                                self.data["rejected"].as_u64().unwrap_or_default().to_string(),
                            )),
                    ),
            )
        } else {
            let mut apps = SettingsGroup::new("Ctrl + Alt + клавиша работает, пока запущен Hub");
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
                let mut controls: Vec<AnyElement> = Vec::new();
                if id != ID && !broken && (p["app"]["enabled"] == true || key.is_some()) {
                    controls.push(
                        Self::button(
                            format!("key-{id}"),
                            if picking {
                                "Нажмите клавишу".into()
                            } else if let Some(k) = key {
                                format!("Ctrl + Alt + {k}")
                            } else {
                                "Назначить клавишу".into()
                            },
                            json!({"ui":"key","id":id}),
                            cx,
                        )
                        .selected(picking)
                        .into_any_element(),
                    );
                }
                let startup = c["startup"][&id].as_bool();
                if let Some(on) = startup {
                    let id = id.clone();
                    controls.push(
                        Switch::new(SharedString::from(format!("start-{id}")), on)
                            .labels("Автозапуск", "Автозапуск")
                            .on_toggle(cx.listener(move |this, on: &bool, w, cx| {
                                this.act(
                                    core(json!({"kind":"startup","id":id,"enabled":on})),
                                    w,
                                    cx,
                                );
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                apps = apps.row(
                    SettingsRow::new(text(&p["name"]))
                        .icon(product_icon(&id))
                        .description(if picking {
                            "A–Z, 0–9   ·   Del снять   ·   Esc отменить".to_owned()
                        } else if busy {
                            "Сочетание недоступно".to_owned()
                        } else if startup.is_none() {
                            "Автозапуск недоступен".to_owned()
                        } else if id == "native.clip" {
                            "Запуск в фоне".to_owned()
                        } else {
                            id.clone()
                        })
                        .control(group(controls, cx)),
                );
            }
            page.group(apps)
        }
    }
    fn update_commands(&self, cx: &mut Context<Self>) -> CommandBar {
        let s = &self.data["online"];
        let queued = s["queue"].as_array().is_some_and(|q| !q.is_empty());
        let busy = !s["downloading"].is_null()
            || !s["ready"].is_null()
            || !self.data["installing"].is_null()
            || queued
            || s["checking"] == true;
        let batch = s["offers"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, o)| o["fresh"] != true)
            .count();
        let mut commands = vec![
            BarCommand::new(Icon::ArrowSync, "Проверить")
                .disabled(busy)
                .on_click(Self::on(json!({"cmd":"check_updates"}), cx)),
            BarCommand::new(Icon::ArrowDownload, "Обновить всё")
                .disabled(busy || batch == 0)
                .on_click(Self::on(json!({"cmd":"update_all"}), cx)),
        ];
        if queued {
            commands.push(
                BarCommand::new(Icon::Dismiss, "Остановить")
                    .separated()
                    .on_click(Self::on(json!({"cmd":"cancel_download"}), cx)),
            );
        }
        CommandBar::new("update-commands", commands)
    }
    fn online_panel(&self, cx: &mut Context<Self>) -> Scroll {
        let s = &self.data["online"];
        let auto = self.data["preferences"]["automatic"] == true;
        let checking = s["checking"] == true;
        let queue: Vec<String> = s["queue"]
            .as_array()
            .into_iter()
            .flatten()
            .map(text)
            .collect();
        let queued = !queue.is_empty();
        let busy = !s["downloading"].is_null()
            || !s["ready"].is_null()
            || !self.data["installing"].is_null()
            || queued;
        let count = update_count(&self.data);
        let errors = s["issues"].as_object().is_some_and(|o| !o.is_empty());
        let summary = if queued {
            let total = s["total"].as_u64().unwrap_or_default() as usize;
            format!(
                "Обновляем {} из {total}   ·   {}",
                total + 1 - queue.len().min(total),
                self.display_name(&queue[0])
            )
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
        let mut pane = Scroll::new("updates");
        if let Some(err) = s["error"].as_str() {
            pane = pane.child(Banner::new("update-error", err.to_owned()).error());
        }
        let mut offers = SettingsGroup::new(summary);
        for (id, o) in s["offers"].as_object().into_iter().flatten() {
            if o["fresh"] == true && s["ready"] != *id && s["downloading"] != *id {
                continue;
            }
            let version = &o["version"];
            let ready = s["ready"] == *id;
            let downloading = s["downloading"] == *id;
            let title = if let Some(current) = self.data["versions"][id.as_str()]
                .as_str()
                .filter(|_| o["fresh"] != true)
            {
                format!(
                    "{}   ·   {current} → {}",
                    self.display_name(id),
                    text(version)
                )
            } else if id == ID {
                format!(
                    "Hub   ·   {} → {}",
                    env!("CARGO_PKG_VERSION"),
                    text(version)
                )
            } else {
                format!("{}   ·   {}", self.display_name(id), text(version))
            };
            if downloading {
                let percent = s["percent"].as_f64().unwrap_or_default() as f32;
                offers = offers.row(
                    ProgressRow::new(
                        SharedString::from(format!("progress-{id}")),
                        title,
                        Some(percent / 100.),
                    )
                    .value(format!("{percent:.0} %"))
                    .action(
                        Icon::Dismiss,
                        "Отменить",
                        Self::on(json!({"cmd":"cancel_download"}), cx),
                    ),
                );
                continue;
            }
            let state = if self.data["installing"] == *id {
                "Установка…".into()
            } else if let Some(reason) = s["failures"][id.as_str()].as_str() {
                format!("Не обновлено: {reason}")
            } else if queued && queue.contains(id) {
                "В очереди".into()
            } else if ready {
                "SHA-256 проверен".into()
            } else {
                format!("{:.1} МиБ", o["size"].as_f64().unwrap_or(0.) / 1048576.)
            };
            let mut controls = Vec::new();
            if !queued && (!busy || ready) {
                let (label, cmd) = if ready {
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
                controls.push(Self::button(format!("offer-{id}"), label, cmd, cx).primary());
            }
            if ready && !queued {
                controls.push(Self::button(
                    format!("cancel-{id}"),
                    "Отменить",
                    json!({"cmd":"cancel_download"}),
                    cx,
                ));
            }
            offers = offers.row(
                SettingsRow::new(title)
                    .icon(product_icon(id))
                    .description(state)
                    .control(group(controls, cx)),
            );
        }
        pane = pane.child(offers);
        if let Some(issues) = s["issues"].as_object().filter(|o| !o.is_empty()) {
            let mut failed = SettingsGroup::new("Не удалось проверить");
            let mut shown = std::collections::BTreeSet::new();
            for (id, err) in issues {
                let reason = text(err);
                if crate::releases::blocks_remaining_checks(&reason) {
                    if shown.insert(reason.clone()) {
                        failed = failed.row(SettingsRow::new(reason).icon(Icon::Warning));
                    }
                } else {
                    failed = failed.row(
                        SettingsRow::new(self.display_name(id))
                            .icon(product_icon(id))
                            .description(reason),
                    );
                }
            }
            pane = pane.child(failed);
        }
        pane.child(
            SettingsGroup::new("Проверка").row(
                SettingsRow::new("Проверять автоматически")
                    .icon(Icon::Clock)
                    .description("При запуске и каждые 6 часов, по актуальным выпускам на GitHub")
                    .control(Switch::new("auto", auto).on_toggle(cx.listener(
                        |this, on: &bool, w, cx| {
                            this.act(json!({"cmd":"auto_check","enabled":on}), w, cx);
                            cx.notify();
                        },
                    ))),
            ),
        )
    }
    fn product(&self, p: &Value) -> Product {
        let id = text(&p["id"]);
        let a = &p["app"];
        let online = &self.data["online"];
        let installed = a.is_object();
        let enabled = a["enabled"] == true;
        let remote = &online["offers"][&id];
        let version = if installed {
            &self.data["versions"][&id]
        } else if remote.is_object() {
            &remote["version"]
        } else {
            &Value::Null
        };
        let issue = online["issues"][&id].as_str();
        let check_failed =
            issue.is_some() || online["error"].is_string() || online["checked"].is_null();
        let badge = if installed {
            if enabled {
                "Установлено"
            } else {
                "Связь отключена"
            }
        } else if remote.is_object() {
            "Preview"
        } else if p["planned"] == true {
            "В планах"
        } else if online["checking"] == true {
            "Проверка…"
        } else if let Some(err) = issue {
            err
        } else if online["error"].is_string() || online["checked"].is_null() {
            "Не проверено"
        } else {
            "Нет установщика"
        };
        let sub = if id == "native.flow" && enabled && self.data["flow"].is_string() {
            text(&self.data["flow"])
        } else {
            text(&p["help"])
        };
        let note = if self.data["installing"] == id {
            if self.data["removing"] == true { "Удаляется" } else { "Идёт установка" }.into()
        } else if online["downloading"] == id {
            format!("Загрузка   {} %", online["percent"])
        } else if version.is_string() {
            format!("{badge}  {}", text(version))
        } else {
            badge.into()
        };
        let mut row = ListRow::new(text(&p["name"]))
            .icon(product_icon(&id))
            .subtitle(sub)
            .detail(note);
        let mut buttons = Vec::new();
        let idle = self.data["installing"].is_null()
            && online["downloading"].is_null()
            && online["queue"].as_array().is_none_or(|q| q.is_empty());
        if self.page == "links" {
            if installed {
                row = row.button(
                    if enabled { "Отключить" } else { "Подключить" },
                    !enabled,
                );
                buttons.push(json!({"cmd":"link","id":id,"enabled":!enabled}));
            }
        } else {
            if enabled {
                row = row.button("Открыть", false);
                buttons.push(json!({"cmd":"open","id":id}));
            }
            if remote.is_object() && idle {
                if online["downloading"].is_null() && online["ready"].is_null() {
                    row = row.button(if installed { "Обновить" } else { "Загрузить" }, true);
                    buttons.push(json!({"ui":"download","id":id,"version":remote["version"]}));
                } else if online["ready"] == id {
                    // The download started here, so finish it here instead of on the Updates page.
                    row = row.button(if installed { "Обновить" } else { "Установить" }, true);
                    buttons.push(json!({"ui":"ask","migration":remote["migration"],"action":{"cmd":"apply","id":id,"version":remote["version"]}}));
                }
            } else if !installed
                && p["planned"] != true
                && online["checking"] != true
                && check_failed
                && idle
            {
                row = row.button("Повторить", false);
                buttons.push(json!({"cmd":"check_updates"}));
            }
        }
        // Beside two buttons a narrow tile has room for the version only; "Открыть" already
        // says that the application is installed.
        if buttons.len() > 1
            && version.is_string()
            && self.data["installing"] != id
            && online["downloading"] != id
        {
            row = row.detail(text(version));
        }
        let mut menu = vec![("О приложении", Icon::Info, json!({"ui":"detail","id":id}))];
        if installed {
            menu.push(("Открыть папку", Icon::FolderOpen, json!({"cmd":"folder","id":id})));
            if enabled {
                for action in a["actions"].as_array().into_iter().flatten() {
                    match action.as_str() {
                        Some("srez.capture.open") => {
                            menu.push(("Сделать снимок", Icon::Camera, json!({"cmd":"capture"})));
                            menu.push(("Настройки Среза", Icon::Settings, json!({"cmd":"settings"})));
                        }
                        Some("clip.history.pause") => {
                            menu.push((
                                "Приостановить историю",
                                Icon::Pause,
                                json!({"cmd":"pause","paused":true}),
                            ));
                            menu.push((
                                "Возобновить историю",
                                Icon::Play,
                                json!({"cmd":"pause","paused":false}),
                            ));
                        }
                        _ => {}
                    }
                }
            }
            menu.push((
                if enabled {
                    "Отключить связь"
                } else {
                    "Включить связь"
                },
                Icon::Link,
                json!({"cmd":"link","id":id,"enabled":!enabled}),
            ));
            // Without its own uninstaller in sight the application is removed in Windows.
            let own = self.data["removable"].as_array().is_some_and(|r| r.contains(&p["id"]));
            if own && idle {
                menu.push((
                    "Удалить",
                    Icon::Delete,
                    json!({"ui":"ask","action":{"cmd":"remove","id":id}}),
                ));
            } else if !own && id != ID {
                menu.push(("Удалить в Windows", Icon::Delete, json!({"cmd":"installed_apps"})));
            }
        }
        (row, buttons, menu)
    }
    fn catalog(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(catalog) = self.local["catalog"].as_array() else {
            return Loading::new("Загрузка каталога…").into_any_element();
        };
        let q = self.search.to_lowercase();
        let installed_only = matches!(self.page.as_str(), "links" | "installed");
        let mut rows = Vec::new();
        let mut ids = Vec::new();
        let mut buttons = Vec::new();
        let mut menus = Vec::new();
        for p in catalog {
            if installed_only && !p["app"].is_object() {
                continue;
            }
            let hay = format!(
                "{} {} {} {} {}",
                p["id"], p["name"], p["help"], p["tags"], p["group"]
            )
            .to_lowercase();
            if q.split_whitespace().all(|w| hay.contains(w)) {
                let (row, actions, menu) = self.product(p);
                rows.push(row);
                ids.push(p["id"].clone());
                buttons.push(actions);
                menus.push(menu);
            }
        }
        let view = cx.entity().downgrade();
        List::new("catalog", rows)
            .tiles(self.data["preferences"]["list"] != true)
            .selected(self.selected.clone())
            .empty(if !q.is_empty() {
                "Ничего не найдено"
            } else {
                "Сначала установите приложение из каталога"
            })
            .on_select(cx.listener(|this, rows: &Vec<usize>, _, cx| {
                this.selected = rows.clone();
                cx.notify();
            }))
            .on_open(cx.listener(move |this, row: &usize, w, cx| {
                if let Some(id) = ids.get(*row) {
                    this.act(json!({"ui":"detail","id":id}), w, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(move |this, at: &(usize, usize), w, cx| {
                if let Some(action) = buttons.get(at.0).and_then(|row| row.get(at.1)) {
                    this.act(action.clone(), w, cx);
                    cx.notify();
                }
            }))
            .menu(move |row| {
                menus
                    .get(row)
                    .into_iter()
                    .flatten()
                    .map(|(label, icon, action)| {
                        let (view, action) = (view.clone(), action.clone());
                        MenuItem::new(*label).icon(*icon).on_click(move |_, w, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.act(action.clone(), w, cx);
                                cx.notify();
                            });
                        })
                    })
                    .collect()
            })
            .into_any_element()
    }
    fn dialog(&self, cx: &mut Context<Self>) -> Option<Dialog> {
        let confirm = &self.local["confirm"];
        let asking = !confirm.is_null();
        let id = if asking {
            confirm["id"].as_str()?
        } else {
            self.local["detail"].as_str()?
        };
        let product = self.local["catalog"]
            .as_array()?
            .iter()
            .find(|p| p["id"] == id);
        let empty = Value::Null;
        let p = product.unwrap_or(&empty);
        let a = &p["app"];
        let installed = a.is_object() || id == ID;
        let enabled = a["enabled"] == true;
        let name = self.display_name(id);
        let online = &self.data["online"];
        let offer = &online["offers"][id];
        let version = if asking && confirm["version"].is_string() {
            text(&confirm["version"])
        } else if installed {
            text(&self.data["versions"][id])
        } else if offer.is_object() {
            text(&offer["version"])
        } else {
            String::new()
        };
        let subtitle = if version.is_empty() {
            text(&p["help"])
        } else if asking && confirm["cmd"] == "apply" {
            format!("Версия {version}  ·  SHA-256 проверен")
        } else {
            format!("{}  ·  {version}", text(&p["help"]))
        };
        let dismiss = Self::on(json!({"ui":"dismiss"}), cx);
        if asking && confirm["cmd"] == "remove" {
            return Some(
                Dialog::new("confirm", format!("Удалить {name}?"), "Удалить")
                    .text(format!(
                        "{subtitle}\n\nСохрани работу в {name}: он закроется без вопросов и будет удалён с этого компьютера. Его настройки и твои файлы останутся."
                    ))
                    .on_confirm(Self::on(json!({"ui":"accept"}), cx))
                    .on_cancel(dismiss),
            );
        }
        if asking {
            let message = if self.local["migration"] == true && id != "native.path" {
                "Установится актуальная сборка, прежняя версия будет удалена. Настройки останутся. Сначала закрой приложение, в том числе в трее."
            } else if self.local["migration"] == true {
                "Path Rebuilt установится отдельно. Перед запуском мастера закройте обе версии Path."
            } else if id == ID {
                "Hub закроется и запустит мастер обновления. Остальные приложения останутся на месте."
            } else if installed {
                "Сохраните работу и закройте приложение, в том числе в трее. Затем запустите мастер обновления."
            } else {
                "Откроется мастер установки. Остальные приложения из каталога установлены не будут."
            };
            let (title, label) = if installed {
                (format!("Обновить {name}?"), "Обновить")
            } else {
                (format!("Установить {name}?"), "Установить")
            };
            return Some(
                Dialog::new("confirm", title, label)
                    .text(format!("{subtitle}\n\n{message}"))
                    .on_confirm(Self::on(json!({"ui":"accept"}), cx))
                    .on_cancel(dismiss),
            );
        }
        let about = format!("{subtitle}\n\n{}", text(&p["about"]));
        let main = if offer.is_object() && online["ready"].is_null() && online["downloading"].is_null() {
            Some(("Загрузить", json!({"ui":"download","id":id,"version":offer["version"]})))
        } else if enabled {
            Some(("Открыть", json!({"cmd":"open","id":id})))
        } else {
            None
        };
        let mut dialog = match main {
            Some((label, action)) => Dialog::new("detail", name, label)
                .cancel_label("Закрыть")
                .on_confirm(cx.listener(move |this, _, w, cx| {
                    this.local["detail"] = Value::Null;
                    this.act(action.clone(), w, cx);
                    cx.notify();
                })),
            None => Dialog::notice("detail", name, "Закрыть"),
        }
        .text(about.trim().to_owned())
        .on_cancel(dismiss);
        // Everything the application offers is in sight here, not only in the row's menu.
        for (label, _, action) in self.product(p).2.into_iter().skip(1) {
            dialog = dialog.action(label, Self::on(action, cx));
        }
        Some(dialog)
    }
}

impl Render for Desktop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = update_count(&self.data);
        let pages = PAGES
            .iter()
            .map(|(id, label, icon)| {
                let item = NavItem::new(*icon, *label);
                if *id == "updates" && updates > 0 {
                    item.badge(updates.to_string())
                } else {
                    item
                }
            })
            .collect();
        let sidebar = Navigation::new("pages", pages)
            .current(PAGES.iter().position(|page| page.0 == self.page))
            .on_select(cx.listener(|this, index: &usize, w, cx| {
                this.act(json!({"ui":"page","page":PAGES[*index].0}), w, cx);
                cx.notify();
            }));
        let footer = Navigation::new(
            "footer",
            vec![
                NavItem::new(Icon::AppsAddIn, "Приложения Windows"),
                NavItem::new(Icon::Settings, "Настройки"),
            ],
        )
        .current((self.page == "core").then_some(1))
        .on_select(cx.listener(|this, index: &usize, w, cx| {
            let action = if *index == 0 {
                json!({"cmd":"installed_apps"})
            } else {
                json!({"ui":"page","page":"core"})
            };
            this.act(action, w, cx);
            cx.notify();
        }));
        let status = if self.data["status"].as_str().is_some_and(|s| !s.is_empty()) {
            text(&self.data["status"])
        } else if self.data["online"]["checking"] == true {
            "Проверка обновлений…".to_string()
        } else if updates > 0 {
            format!("Доступно обновлений · {updates}")
        } else {
            "Windows 11   ·   Preview".to_string()
        };
        let frame = Frame::new("Hub")
            .sidebar(sidebar)
            .sidebar_footer(footer)
            .status(status, concat!("Hub   ", env!("CARGO_PKG_VERSION")))
            .dialog(self.dialog(cx))
            .on_key(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                this.key(e, w, cx);
                cx.notify();
            }));
        match self.page.as_str() {
            "core" => frame.content(self.settings(cx)),
            "updates" => frame
                .commands(self.update_commands(cx))
                .content(self.online_panel(cx)),
            page => {
                let frame = frame
                    .address(
                        TextField::new(&self.query)
                            .icon(Icon::Search)
                            .clearable("Очистить поиск"),
                    )
                    .content(self.catalog(cx));
                if page == "links" {
                    frame
                } else {
                    let alpha = self.data["preferences"]["alphabetical"] == true;
                    let list = self.data["preferences"]["list"] == true;
                    frame.commands(CommandBar::new(
                        "catalog-commands",
                        vec![
                            BarCommand::new(
                                if list { Icon::Grid } else { Icon::List },
                                if list { "Сеткой" } else { "Списком" },
                            )
                            .on_click(Self::on(
                                json!({"cmd":"preferences","list":!list,"alphabetical":alpha}),
                                cx,
                            )),
                            BarCommand::new(Icon::ArrowSort, "По алфавиту")
                                .selected(alpha)
                                .on_click(Self::on(
                                    json!({"cmd":"preferences","list":list,"alphabetical":!alpha}),
                                    cx,
                                )),
                            BarCommand::new(Icon::ArrowClockwise, "Обновить список")
                                .on_click(Self::on(json!({"cmd":"refresh"}), cx)),
                        ],
                    ))
                }
            }
        }
    }
}

fn clear_stale_registration(id: &str, removed: &std::path::Path) {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let marker = std::path::PathBuf::from(base)
        .join("native")
        .join("components")
        .join(format!("{id}.path"));
    let Ok(text) = std::fs::read_to_string(&marker) else {
        return;
    };
    let pointed = std::path::PathBuf::from(text.trim_start_matches('\u{feff}').trim_end());
    let same = pointed
        .to_string_lossy()
        .eq_ignore_ascii_case(&removed.to_string_lossy());
    if same {
        let _ = std::fs::remove_file(&marker);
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
    fn fits_small_work_areas() {
        assert_eq!(fit_window(1024., 720.), (976., 644.));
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
