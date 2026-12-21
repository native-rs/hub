//! Offscreen native GPUI smoke with synthetic broker payloads; no OS actions.
#[path = "../../src/catalog.rs"]
mod catalog;
#[path = "../../src/hub_view.rs"]
mod hub_view;
use gpui::{prelude::*, *};
use gpui_renderer_wgpu::CosmicTextSystem;
use native_ui::{Profile, gpui_kit::init};
use serde_json::{Value, json};
use std::sync::Arc;

const ID: &str = "native.hub";
fn fixture(theme: &str) -> Value {
    let mut data = json!({
        "preferences":{"theme":theme,"automatic":true,"alphabetical":false,"tray":false},
        "core":{"settings":{"shared":{"notifications":true}},"startup":{"native.hub":true,"native.clip":true}},
        "apps":[
            {"id":"native.path","name":"Path","enabled":true},
            {"id":"native.flow","name":"Flow","enabled":true},
            {"id":"native.srez","name":"Срез","enabled":true,"actions":["srez.capture.open"]},
            {"id":"native.clip","name":"Clip","enabled":true,"actions":["clip.history.pause"]}
        ],
        "versions":{"native.path":"0.3.70","native.flow":"0.3.2","native.srez":"0.1.20","native.clip":"0.9.3"},
        "removable":["native.path","native.flow","native.clip"],
        "online":{"offers":{
            "native.flow":{"version":"0.3.3","fresh":false,"size":19253635},
            "native.clip":{"version":"0.9.4","fresh":false,"size":8082724},
            "native.pack":{"version":"0.3.1","fresh":true},
            "native.run":{"version":"0.1.4","fresh":true},
            "native.peek":{"version":"0.1.8","fresh":true},
            "native.find":{"version":"0.1.4","fresh":true},
            "native.disk":{"version":"0.1.2","fresh":true}
        },"checked":1}
    });
    if theme == "dark" {
        data["online"]["downloading"] = json!("native.flow");
        data["online"]["percent"] = json!(62);
    }
    data
}

fn shell_fixture(theme: &str, running: Value, version: &str) -> Value {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    json!({
        "preferences":{"theme":theme},
        "apps":[{"id":"native.shell","name":"Shell","enabled":true}],
        "removable":["native.shell"],
        "versions":{"native.shell":version},
        "shell_running":running,
        "online":{"offers":{},"checked":now}
    })
}

fn draw(app: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    app.run_until_parked();
    app.update_window(handle, |_, w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    })
    .unwrap();
    app.run_until_parked()
}

fn press(app: &mut HeadlessAppContext, handle: AnyWindowHandle, key: &'static str) {
    app.update_window(handle, |_, w, cx| {
        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
    })
    .unwrap();
    draw(app, handle);
}
fn click(app: &mut HeadlessAppContext, handle: AnyWindowHandle, x: f32, y: f32) {
    app.update_window(handle, |_, w, cx| {
        let p = point(px(x), px(y));
        w.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: p,
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: p,
                modifiers: Default::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    draw(app, handle);
}

fn check_snapshots(
    app: &mut HeadlessAppContext,
    win: WindowHandle<hub_view::Desktop>,
    theme: &str,
    commands: &std::sync::mpsc::Receiver<Value>,
    out: &std::path::Path,
) {
    use std::time::Duration;
    let handle = win.into();
    press(app, handle, "ctrl-4");
    let mut before = fixture(theme);
    before["online"]["downloading"] = Value::Null;
    before["online"]["current"] = json!(["native.path", "native.srez"]);
    let first = json!({"checking":true});
    win.update(app, |v, w, cx| {
        let mut data = before.clone();
        data["online"] = json!({});
        v.receive(data, w, cx);
    })
    .unwrap();
    draw(app, handle);
    press(app, handle, "f5");
    assert_eq!(commands.try_recv().unwrap(), json!({"cmd":"check_updates"}));
    win.update(app, |v, w, cx| {
        let mut data = before.clone();
        data["online"] = first.clone();
        v.receive(data, w, cx);
    })
    .unwrap();
    draw(app, handle);
    let initial = app.capture_screenshot(handle).unwrap();
    initial
        .save(out.join(format!("Hub-check-first-{theme}.png")))
        .unwrap();
    // Headless screenshot capture draws the scene but does not send platform
    // presentation callbacks. Rotation is exercised in the Windows smoke.
    press(app, handle, "f5");
    assert!(
        commands.try_recv().is_err(),
        "no second request while checking"
    );

    app.update(|cx| cx.set_reduce_motion(true));
    draw(app, handle);
    let still = app.capture_screenshot(handle).unwrap();
    app.advance_clock(Duration::from_millis(330));
    draw(app, handle);
    let still_later = app.capture_screenshot(handle).unwrap();
    still_later
        .save(out.join(format!("Hub-check-reduced-{theme}.png")))
        .unwrap();
    assert!(
        still.as_raw() == still_later.as_raw(),
        "reduced motion is static"
    );
    app.update(|cx| cx.set_reduce_motion(false));

    win.update(app, |v, w, cx| v.receive(before.clone(), w, cx))
        .unwrap();
    draw(app, handle);
    let completed = app.capture_screenshot(handle).unwrap();
    press(app, handle, "f5");
    assert_eq!(commands.try_recv().unwrap(), json!({"cmd":"check_updates"}));
    win.update(app, |v, w, cx| {
        let mut cached = before.clone();
        cached["online"]["checking"] = json!(true);
        v.receive(cached, w, cx);
    })
    .unwrap();
    draw(app, handle);
    let repeated = app.capture_screenshot(handle).unwrap();
    repeated
        .save(out.join(format!("Hub-check-repeat-{theme}.png")))
        .unwrap();
    // At 200%, compare the text and icons in all update rows, not their
    // action buttons (which are correctly disabled in the checking state).
    assert!(
        (406..828)
            .all(|y| (456..1650).all(|x| completed.get_pixel(x, y) == repeated.get_pixel(x, y))),
        "repeat check keeps the list at the same position"
    );
    click(app, handle, 918., 230.);
    assert!(
        commands.try_recv().is_err(),
        "cached offer cannot be downloaded during refresh"
    );

    win.update(app, |v,w,cx| {
        let mut failed = before;
        failed["online"] = json!({"checking":false,"checked":1, "issues":{"native.path":"Нет соединения с GitHub"}});
        v.receive(failed,w,cx);
    }).unwrap();
    draw(app, handle);
    let error = app.capture_screenshot(handle).unwrap();
    error
        .save(out.join(format!("Hub-check-error-{theme}.png")))
        .unwrap();
    app.advance_clock(Duration::from_millis(330));
    draw(app, handle);
    assert!(
        error.as_raw() == app.capture_screenshot(handle).unwrap().as_raw(),
        "no animation after failure"
    );
    press(app, handle, "f5");
    assert_eq!(commands.try_recv().unwrap(), json!({"cmd":"check_updates"}));
}

fn main() {
    let path = std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap();
    std::fs::create_dir_all(&path).unwrap();
    // The look is a file of the person; the frames keep theirs in the output folder.
    let profile = path.join("profile");
    let _ = std::fs::remove_dir_all(&profile);
    // SAFETY: nothing else runs yet.
    unsafe {
        std::env::set_var(
            "LOCALAPPDATA",
            std::fs::canonicalize(&path).unwrap().join("profile"),
        )
    };
    let mut app = HeadlessAppContext::with_platform(
        Arc::new(CosmicTextSystem::new("Inter")),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    for (theme, width) in [("light", 600.), ("dark", 724.)] {
        let (_updates, rx) = async_channel::unbounded();
        let (send, commands) = std::sync::mpsc::channel::<Value>();
        let win = app
            .open_window(size(px(width), px(520.)), |w, cx| {
                init(Profile::DEFAULT, cx);
                cx.new(|cx| {
                    let mut h = hub_view::Desktop::new(
                        Box::new(|_| (Box::new(move |cmd| send.send(cmd).unwrap()), rx)),
                        0,
                        w,
                        cx,
                    );
                    h.receive(shell_fixture(theme, json!(false), "0.1.0"), w, cx);
                    h
                })
            })
            .unwrap();
        let handle = win.into();
        app.simulate_window_scale_factor_change(handle, 2.);
        draw(&mut app, handle);
        app.capture_screenshot(handle)
            .unwrap()
            .save(path.join(format!("Hub-Shell-show-{theme}.png")))
            .unwrap();
        click(&mut app, handle, width - 170., 230.);
        assert_eq!(
            commands.try_recv().unwrap(),
            json!({"cmd":"shell_session","enabled":true})
        );
        win.update(&mut app, |v, w, cx| {
            v.receive(shell_fixture(theme, json!(true), "0.1.0"), w, cx)
        })
        .unwrap();
        draw(&mut app, handle);
        app.capture_screenshot(handle)
            .unwrap()
            .save(path.join(format!("Hub-Shell-hide-{theme}.png")))
            .unwrap();
        click(&mut app, handle, width - 170., 230.);
        assert_eq!(
            commands.try_recv().unwrap(),
            json!({"cmd":"shell_session","enabled":false})
        );
        win.update(&mut app, |v, w, cx| {
            v.receive(shell_fixture(theme, Value::Null, "0.1.0"), w, cx)
        })
        .unwrap();
        draw(&mut app, handle);
        click(&mut app, handle, width - 170., 230.);
        assert!(commands.try_recv().is_err());
        win.update(&mut app, |v, w, cx| {
            let mut unverified = shell_fixture(theme, json!(true), "0.1.0");
            unverified["removable"] = json!([]);
            v.receive(unverified, w, cx);
        })
        .unwrap();
        draw(&mut app, handle);
        click(&mut app, handle, width - 170., 230.);
        assert!(commands.try_recv().is_err());
        win.update(&mut app, |v, w, cx| {
            v.receive(shell_fixture(theme, json!(true), "0.1.1"), w, cx)
        })
        .unwrap();
        draw(&mut app, handle);
        click(&mut app, handle, width - 110., 230.);
        assert_eq!(
            commands.try_recv().unwrap(),
            json!({"cmd":"shell_session","enabled":false})
        );

        win.update(&mut app, |v, w, cx| {
            let mut active = shell_fixture(theme, json!(true), "0.1.0");
            active["online"]["offers"]["native.shell"] = json!({"version":"0.1.1","fresh":false});
            v.receive(active, w, cx);
        })
        .unwrap();
        draw(&mut app, handle);
        press(&mut app, handle, "f5");
        assert_eq!(commands.try_recv().unwrap(), json!({"cmd":"check_updates"}));
        press(&mut app, handle, "ctrl-4");
        click(&mut app, handle, width - 110., 230.);
        assert_eq!(
            commands.try_recv().unwrap(),
            json!({"cmd":"download","id":"native.shell","version":"0.1.1"})
        );
        app.update_window(handle, |_, w, _| w.remove_window())
            .unwrap();
        app.run_until_parked();
    }
    for theme in ["light", "dark"] {
        let (_updates, rx) = async_channel::unbounded();
        let (send, commands) = std::sync::mpsc::channel::<Value>();
        let win = app
            .open_window(size(px(1032.), px(746.)), |w, cx| {
                init(Profile::DEFAULT, cx);
                cx.new(|cx| {
                    let mut h = hub_view::Desktop::new(
                        Box::new(|_| (Box::new(move |cmd| send.send(cmd).unwrap()), rx)),
                        0,
                        w,
                        cx,
                    );
                    h.receive(fixture(theme), w, cx);
                    h
                })
            })
            .unwrap();
        let handle = win.into();
        app.simulate_window_scale_factor_change(handle, 2.);
        draw(&mut app, handle);
        let frame = app.capture_screenshot(handle).unwrap();
        assert_eq!(frame.dimensions(), (2064, 1492));
        frame.save(path.join(format!("Hub-{theme}.png"))).unwrap();
        // The accent of each application: Settings > Colours > Pack > a point of the wheel.
        click(&mut app, handle, 104., 646.);
        click(&mut app, handle, 270., 237.);
        click(&mut app, handle, 958., 344.);
        click(&mut app, handle, 529., 414.);
        app.capture_screenshot(handle)
            .unwrap()
            .save(path.join(format!("Hub-colors-{theme}.png")))
            .unwrap();
        let look = native_ui::look();
        assert!(
            look.contains("accent.flow=#"),
            "the wheel saved Flow's accent: {look:?}"
        );
        native_ui::edit_look(|_| String::new()).unwrap();
        click(&mut app, handle, 104., 105.); // back to all programs
        if theme == "light" {
            press(&mut app, handle, "f5");
            assert_eq!(commands.try_recv().unwrap(), json!({"cmd":"check_updates"}));
            press(&mut app, handle, "ctrl-4");
            assert!(commands.try_recv().is_err());
            // First update row: fetch, await the worker's verified-stage
            // message, then show and accept the native installation dialog.
            click(&mut app, handle, 918., 230.);
            assert_eq!(
                commands.try_recv().unwrap(),
                json!({"cmd":"download","id":"native.flow","version":"0.3.3"})
            );
            win.update(&mut app, |v, w, cx| {
                let mut ready = fixture("light");
                ready["online"]["ready"] = json!("native.flow");
                v.receive(ready, w, cx);
            })
            .unwrap();
            draw(&mut app, handle);
            click(&mut app, handle, 918., 230.);
            let staged = app.capture_screenshot(handle).unwrap();
            staged.save(path.join("Hub-install.png")).unwrap();
            press(&mut app, handle, "escape");
            assert!(commands.try_recv().is_err());
            click(&mut app, handle, 918., 230.);
            press(&mut app, handle, "enter");
            assert_eq!(
                commands.try_recv().unwrap(),
                json!({"cmd":"apply","id":"native.flow","version":"0.3.3"})
            );

            win.update(&mut app, |v, w, cx| v.receive(fixture("light"), w, cx))
                .unwrap();
            draw(&mut app, handle);
            click(&mut app, handle, 104., 146.); // overview
            click(&mut app, handle, 988., 286.); // Clip …
            press(&mut app, handle, "end"); // confirmed native uninstaller
            press(&mut app, handle, "enter");
            app.capture_screenshot(handle)
                .unwrap()
                .save(path.join("Hub-remove.png"))
                .unwrap();
            press(&mut app, handle, "escape");
            assert!(commands.try_recv().is_err());
            click(&mut app, handle, 988., 286.);
            press(&mut app, handle, "end");
            press(&mut app, handle, "enter");
            press(&mut app, handle, "tab"); // safe button selected initially
            press(&mut app, handle, "enter");
            assert_eq!(
                commands.try_recv().unwrap(),
                json!({"cmd":"remove","id":"native.clip"})
            );

            click(&mut app, handle, 104., 646.); // Settings
            app.capture_screenshot(handle)
                .unwrap()
                .save(path.join("Hub-settings.png"))
                .unwrap();
            press(&mut app, handle, "ctrl-4");
            app.capture_screenshot(handle)
                .unwrap()
                .save(path.join("Hub-updates.png"))
                .unwrap();
            assert!(commands.try_recv().is_err());
            println!(
                "PASS: F5, Ctrl+4, download > verified > cancel/confirm, overflow > remove with safe focus, settings"
            );
        }
        check_snapshots(&mut app, win, theme, &commands, &path);
        app.update_window(handle, |_, w, _| w.remove_window())
            .unwrap();
        app.run_until_parked();
    }
}
