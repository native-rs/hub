use super::*;
use native_bridge::{
    instance::SingleInstance,
    window::{WindowChrome, apply_chrome},
};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::{
    cell::RefCell,
    mem::zeroed,
    num::NonZeroIsize,
    ptr::{null, null_mut},
    sync::mpsc,
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    w,
};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtWindows};
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Preferences {
    list: bool,
    alphabetical: bool,
    #[serde(default)]
    automatic: bool,
}

struct Host(NonZeroIsize);
impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(self.0)))
        })
    }
}
thread_local! {static VIEW:RefCell<Option<WebView>>=const{RefCell::new(None)};}
const UPDATE: u32 = WM_APP + 28;
const CLASS: *const u16 = w!("native.hub.window");
fn resize(hwnd: HWND) {
    VIEW.with_borrow(|slot| {
        if let Some(view) = slot {
            let mut rect = RECT::default();
            unsafe {
                GetClientRect(hwnd, &mut rect);
            }
            let _ = view.set_bounds(wry::Rect {
                position: wry::dpi::PhysicalPosition::new(0, 0).into(),
                size: wry::dpi::PhysicalSize::new(
                    rect.right.max(1) as u32,
                    rect.bottom.max(1) as u32,
                )
                .into(),
            });
        }
    });
}
fn chrome(hwnd: HWND) {
    let _ = apply_chrome(
        hwnd as isize,
        WindowChrome {
            dark_mode: native_contracts::core::preferences(ID).theme.dark(
                native_bridge::theme::detect_system_theme()
                    == native_bridge::theme::SystemTheme::Dark,
            ),
            ..Default::default()
        },
    );
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_SIZE => {
                resize(hwnd);
                0
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                0
            }
            WM_SETTINGCHANGE => {
                chrome(hwnd);
                0
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(lp as *mut MINMAXINFO);
                let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                info.ptMinTrackSize = POINT {
                    x: 460 * dpi / 96,
                    y: 420 * dpi / 96,
                };
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = match SingleInstance::acquire(&ID[7..]) {
        Ok(g) => g,
        Err(native_bridge::instance::InstanceError::AlreadyRunning) => {
            unsafe {
                let old = FindWindowW(CLASS, null());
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
    let hwnd = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(null());
        let spec = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            hIcon: LoadIconW(module, 1usize as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: CLASS,
            ..zeroed()
        };
        if RegisterClassW(&spec) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let dpi = GetDpiForSystem() as i32;
        let mut area = RECT::default();
        let valid =
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0) != 0;
        let (x, y, width, height) = if valid {
            let w = (1120 * dpi / 96).min(area.right - area.left);
            let h = (808 * dpi / 96).min(area.bottom - area.top);
            (
                area.left + (area.right - area.left - w) / 2,
                area.top + (area.bottom - area.top - h) / 2,
                w,
                h,
            )
        } else {
            (
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1120 * dpi / 96,
                808 * dpi / 96,
            )
        };
        CreateWindowExW(
            0,
            CLASS,
            w!("native. / Hub"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            module,
            null(),
        )
    };
    let host = Host(NonZeroIsize::new(hwnd as isize).ok_or_else(io::Error::last_os_error)?);
    chrome(hwnd);
    let (send, events) = mpsc::sync_channel::<Command>(16);
    let (publish, updates) = mpsc::sync_channel::<String>(8);
    let target = hwnd as usize;
    let mut ctx = wry::WebContext::new(Some(
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
            .join("native")
            .join(ID)
            .join("webview"),
    ));
    let html = include_str!("../ui/index.html")
        .replace("__TOKENS__", include_str!("../ui/native-ui.v2.css"))
        .replace("__STYLE__", include_str!("../ui/style.css"))
        .replace("__ICONS__", include_str!("../ui/icons.js"))
        .replace("__CORE__", include_str!("../ui/core.js"))
        .replace("__ONLINE__", include_str!("../ui/online.js"))
        .replace("__SCRIPT__", include_str!("../ui/script.js"))
        .replace("__DIRECTORY__", include_str!("../catalog.v1.json"))
        .replace("__VERSION__", env!("CARGO_PKG_VERSION"));
    let view = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_html(html)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_devtools(false)
        .with_navigation_handler(|s| s == "about:blank" || s.starts_with("data:text/html"))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if req.body().len() < 1024
                && let Ok(cmd) = serde_json::from_str(req.body())
            {
                let _ = send.try_send(cmd);
            }
        })
        .build_as_child(&host)?;
    VIEW.with_borrow_mut(|slot| *slot = Some(view));
    resize(hwnd);
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
    }
    std::thread::spawn(move || {
        let mut previous = None;
        let mut active: Option<(String, std::process::Child)> = None;
        let prefs_path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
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
                    unsafe {
                        PostMessageW(target as HWND, WM_SETTINGCHANGE, 0, 0);
                    }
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
                unsafe {
                    PostMessageW(target as HWND, WM_SETTINGCHANGE, 0, 0);
                }
                refresh = true;
            }
            let current = flow_label(&catalog);
            if !refresh && changed.is_none() && last_scan.elapsed() < Duration::from_secs(20) {
                if previous != current {
                    let payload = serde_json::json!(current);
                    if publish
                        .send(format!("window.updateFlow({payload})"))
                        .is_err()
                    {
                        break;
                    }
                    unsafe {
                        PostMessageW(target as HWND, UPDATE, 0, 0);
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
            if publish.send(format!("window.render({payload})")).is_err() {
                break;
            }
            unsafe {
                PostMessageW(target as HWND, UPDATE, 0, 0);
            }
        }
    });
    unsafe {
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.hwnd == hwnd && msg.message == UPDATE {
                while let Ok(js) = updates.try_recv() {
                    VIEW.with_borrow(|slot| {
                        if let Some(v) = slot {
                            let _ = v.evaluate_script(&js);
                        }
                    });
                }
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    VIEW.with_borrow_mut(Option::take);
    Ok(())
}

// Read one anonymous SDK snapshot without touching Flow's private job list.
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
