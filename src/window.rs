use super::*;
use gpui::App;
use native_ui::Profile;
use native_ui::gpui_kit::{WindowSpec, init, open_window};
use crate::hub_view::{Desktop, Start};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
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

fn fit_window(width: f32, height: f32) -> (f32, f32) {
    ((width - 48.).clamp(600., 1032.), (height - 76.).clamp(414., 746.))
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
                let mut binding_feedback: Option<(&'static str, std::time::Instant)> = None;
                let mut pending_binding = crate::signed_binding::Pending::default();
                let mut latest_binding_id: Option<String> = None;
                let mut active: Option<(String, std::process::Child)> = None;
                let mut removing: Option<crate::removal::Removal> = None;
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
                let mut shell_running = None;
                let mut last_poll = std::time::Instant::now();
                let mut last_scan = std::time::Instant::now();
                let mut subscription = native_contracts::runtime::Subscription::new(&catalog);
                let mut last_discovery = std::time::Instant::now();
                loop {
                    let delay = if core.has_keys() {
                        Duration::from_millis(65)
                    } else if online.busy() || pending_binding.busy() {
                        Duration::from_millis(120)
                    } else if active.is_some() {
                        Duration::from_millis(450)
                    } else {
                        Duration::from_secs(2)
                    };
                    let mut status = "";
                    let event = events.recv_timeout(delay);
                    if matches!(&event, Ok(cmd) if !matches!(cmd, Command::Refresh)) {
                        binding_feedback = None;
                        latest_binding_id = None;
                    }
                    let mut refresh = match event {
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
                                match online.launch(&catalog, &id, &version, false) {
                                    Ok(child) => {
                                        if id == ID {
                                            crate::tray::quit(target as isize);
                                        }
                                        pending_binding.cancel(&id);
                                        active = Some((id, child));
                                    }
                                    Err(msg) => status = msg,
                                }
                            }
                            true
                        }
                        Ok(Command::SwitchPath { old_version, version }) => {
                            status = if active.is_some() || online.pending() {
                                "Сначала заверши текущее действие"
                            } else {
                                match crate::versions::switch_path(&catalog, &old_version, &version) {
                                    Ok(()) => {
                                        online.invalidate(&catalog);
                                        "Hub теперь открывает актуальный Path"
                                    }
                                    Err(message) => message,
                                }
                            };
                            true
                        }
                        Ok(Command::ShellSession { .. }) if active.is_some() => {
                            status = "Сначала заверши текущее действие";
                            true
                        }
                        Ok(Command::Remove { ref id }) if id == "native.shell" && active.is_none()
                            && !online.busy() && crate::versions::disable_shell(&catalog).is_err() => {
                            status = "Не удалось отключить Shell. Удаление отменено.";
                            true
                        }
                        Ok(Command::Remove { id }) => {
                            if active.is_some() || online.busy() {
                                status = "Сначала заверши текущее действие"
                            } else {
                                let current = catalog.find(&id);
                                let app = current.as_ref();
                                let found = app.and_then(crate::versions::uninstaller);
                                let executable = app.map(|app| app.executable.clone());
                                // Earlier wizards (Inno Setup, NSIS) do not close a running program:
                                // they would drop its entry in Windows and leave the program behind.
                                // A running program's file cannot be opened for writing.
                                let busy = found.as_ref().is_some_and(|(_, arguments)| {
                                    !arguments.contains(&"/silent")
                                        && executable.as_ref().is_some_and(|exe| {
                                            std::fs::OpenOptions::new().write(true).open(exe).is_err()
                                        })
                                });
                                match found.filter(|_| !busy).and_then(|(program, arguments)| {
                                    let app = app?;
                                    crate::versions::start_removal(app, &program, arguments)
                                }) {
                                    _ if busy => {
                                        status = "Сначала закрой приложение, в том числе в трее"
                                    }
                                    Some(Ok((child, removal))) => {
                                        pending_binding.cancel(&id);
                                        active = Some((id, child));
                                        removing = Some(removal);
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
                        Ok(Command::Link { id, enabled }) if crate::runtime_binding::owner(&id).is_some() => {
                            latest_binding_id = Some(id.clone());
                            status = if crate::runtime_binding::blocks_live_during_install(&id, active.as_ref().map(|(id,_)| id.as_str())) {
                                pending_binding.cancel(&id);
                                "Сначала заверши установку или удаление этого приложения."
                            } else {
                                crate::runtime_binding::set(&catalog, &id, enabled, &mut pending_binding)
                                    .unwrap_or("Не удалось сохранить состояние связи.")
                            };
                            binding_feedback = Some((status, std::time::Instant::now()));
                            true
                        }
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
                                if let Some(removal) = removing.as_mut() {
                                    use crate::removal::Outcome;
                                    let waiting = removal.waiting();
                                    let outcome = removal.after_exit(ok, std::time::Instant::now());
                                    match outcome {
                                        Outcome::Waiting if !waiting => {
                                            status = "Завершается удаление…";
                                            refresh = true;
                                        }
                                        Outcome::Waiting => {}
                                        finished => {
                                            if finished == Outcome::Complete {
                                                clear_stale_registration(active_id, &removal.executable);
                                            }
                                            status = match finished {
                                                Outcome::Complete => "Приложение удалено",
                                                Outcome::TimedOut => "Очистка файлов не завершена. Повтори попытку позже.",
                                                _ => "Удаление не завершилось. Закрой приложение и повтори.",
                                            };
                                            removing = None;
                                            active = None;
                                            refresh = true;
                                        }
                                    }
                                } else {
                                if !online.queued() {
                                    status = if ok {
                                        "Мастер завершил работу"
                                    } else {
                                        "Установка отменена или прервана"
                                    };
                                }
                                active = None;
                                online.installed(&catalog, ok);
                                refresh = true;
                                }
                            }
                        }
                    }
                    while let Some((request, result)) = pending_binding.poll() {
                        if crate::runtime_binding::blocks_live_during_install(&request.id, active.as_ref().map(|(id,_)|id.as_str())) {
                            // Never send a binding request during that component's
                            // install/uninstall. A later explicit click can retry.
                            continue;
                        }
                        if let Some(feedback) = crate::runtime_binding::finish_pending(&catalog, &request, result) {
                            refresh = true;
                            if status.is_empty() && latest_binding_id.as_deref() == Some(request.id.as_str()) {
                                status = feedback;
                                binding_feedback = Some((feedback, std::time::Instant::now()));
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
                            pending_binding.cancel(&started.0);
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
                    if refresh || changed.is_some() || !online.busy() {
                        let now = crate::versions::shell_running(&subscription.current().apps);
                        refresh |= now != shell_running;
                        shell_running = now;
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
                            .filter(|app| app.id != ID && app.id != "native.shell" && app.enabled)
                            .map(|app| (app.id.clone(), app.name.clone()))
                            .collect(),
                    );
                    let removable: Vec<_> = apps
                        .iter()
                        .filter(|app| crate::versions::uninstaller(app).is_some())
                        .map(|app| &app.id)
                        .collect();
                    let path_switch = crate::versions::path_switch(&catalog).map(|p| {
                        serde_json::json!({"old_version": p.old_version, "version": p.version})
                    });
                    // Keep the result of the user's click legible during ordinary feed polls,
                    // but do not imply it is a continuously monitored key state.
                    if status.is_empty() {
                        status = binding_feedback
                            .filter(|(_, since)| since.elapsed() < Duration::from_secs(8))
                            .map_or("", |(message, _)| message);
                    } else if binding_feedback.is_some_and(|(message, _)| message != status) {
                        binding_feedback = None;
                    }
                    let payload = serde_json::json!({"shell_running":shell_running,"path_switch":path_switch,"removable":removable,"removing":removing.is_some(),"core":core.state(apps),"online":online.state(),"preferences":preferences,"apps":apps,"manifests":snapshot.manifests,"rejected":snapshot.rejected,"flow":previous,"status":status,"versions":versions,"installing":active.as_ref().map(|(id,_)|id)});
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

fn open(size: (f32, f32), start: Start) {
    gpui_platform::application().run(move |cx: &mut App| {
        init(Profile::DEFAULT, cx);
        open_window(
            WindowSpec::new("native. / Hub", size.0, size.1).min_size(600., 414.),
            cx,
            move |w, cx| {
                let hwnd = match HasWindowHandle::window_handle(w)
                    .expect("native window handle")
                    .as_raw()
                {
                    RawWindowHandle::Win32(win) => win.hwnd.get() as usize,
                    _ => unreachable!(),
                };
                w.on_window_should_close(cx, move |_, _| {
                    if crate::tray::keeps_running() {
                        crate::tray::hide(hwnd as isize);
                        false
                    } else {
                        crate::tray::remove();
                        true
                    }
                });
                Desktop::new(start, hwnd, w, cx)
            },
        );
    });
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
    use crate::hub_view::update_count;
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
