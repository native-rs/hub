use super::*;

fn fixture(build: Build, dir: &str, check: impl FnOnce(Evidence<'_>)) {
    let pin = build.pin();
    let app = format!(r"{dir}\{}", pin.exe);
    let receipt = format!(r"{dir}\Uninstall.exe");
    let uninstall = format!("\"{receipt}\"");
    let rows = [Registration {
        key: pin.key,
        version: pin.version,
        location: dir,
        icon: &app,
        publisher: "native.",
        uninstall: &uninstall,
        quiet_uninstall: &format!("{uninstall} /silent"),
    }];
    check(Evidence {
        id: pin.id,
        registrations: &rows,
        complete_and_locked: true,
        marker: &app,
        program: &app,
        receipt: &receipt,
        program_sha256: pin.app_hash,
        receipt_sha256: pin.receipt_hash,
    });
}

const DIR: &str = r"D:\Программы тест\Example";

#[test]
fn rejects_aliases_even_if_every_path_agrees() {
    for dir in [
        r"C:\",
        r"C:local",
        r"\\example\test",
        r"\\?\C:\test",
        r"C:\.\a",
        r"C:\x\..\a",
        r"C:\test\\path",
        r"C:\foo.",
        r"C:\a ",
        r"C:\ads:b",
        r"C:\nul.txt",
        r"D:\LPT¹",
        r"C:\one/two",
        "D:\\a\0b",
    ] {
        fixture(Build::Shell010, dir, |e| {
            assert_eq!(inspect(e).err(), Some(Refusal::Locator))
        });
    }
}

#[test]
fn no_fallback_on_conflict_or_untrusted_program_bytes() {
    for build in [Build::Shell010, Build::Pack033] {
        fixture(build, DIR, |e| {
            let row = e.registrations[0];
            assert_eq!(inspect(e).unwrap().build(), build);
            for invalid in [
                Evidence {
                    id: "native.example",
                    ..e
                },
                Evidence { marker: "", ..e },
                Evidence {
                    program: r"D:\other\Shell.exe",
                    ..e
                },
                Evidence {
                    receipt: r"D:\other\Uninstall.exe",
                    ..e
                },
                Evidence {
                    program_sha256: e.receipt_sha256,
                    ..e
                },
                Evidence {
                    receipt_sha256: e.program_sha256,
                    ..e
                },
                Evidence {
                    complete_and_locked: false,
                    ..e
                },
                Evidence {
                    registrations: &[],
                    ..e
                },
                Evidence {
                    registrations: &[row, row],
                    ..e
                },
                Evidence {
                    registrations: &[Registration {
                        key: "native.Pack_is1",
                        ..row
                    }],
                    ..e
                },
                Evidence {
                    registrations: &[Registration {
                        version: "0.1.1",
                        ..row
                    }],
                    ..e
                },
                Evidence {
                    registrations: &[Registration {
                        publisher: "other",
                        ..row
                    }],
                    ..e
                },
                Evidence {
                    registrations: &[Registration {
                        icon: "unknown",
                        ..row
                    }],
                    ..e
                },
                Evidence {
                    registrations: &[Registration {
                        uninstall: row.quiet_uninstall,
                        ..row
                    }],
                    ..e
                },
                Evidence {
                    registrations: &[Registration {
                        quiet_uninstall: &format!("{} /extra", row.quiet_uninstall),
                        ..row
                    }],
                    ..e
                },
            ] {
                assert!(inspect(invalid).is_err());
            }
        });
    }
}

#[test]
fn shell_only_confirms_observed_transitions() {
    use Activity::*;
    use Request::*;
    fixture(Build::Shell010, DIR, |e| {
        let shell = inspect(e).unwrap();
        assert_eq!(
            shell
                .plan(Request::Status, Unavailable, None)
                .session_argument(),
            Some("--status")
        );
        let start = shell.plan(Enable, Stopped, Some(3));
        assert_eq!(start.session_argument(), Some("--enable"));
        assert!(shell.confirmed(start, true, shell, Running, Some(0)));
        assert_eq!(shell.plan(Enable, Running, Some(0)), Plan::AlreadySatisfied);
        let stop = shell.plan(Disable, Running, Some(0));
        assert_eq!(stop.session_argument(), Some("--disable"));
        for (observed, code) in [
            (Running, Some(0)),
            (Running, Some(3)),
            (Stopped, None),
            (Unavailable, Some(3)),
            (Stopped, Some(1)),
        ] {
            assert_ne!(
                shell.status(observed, code).enablement,
                Enablement::Disabled
            );
            assert!(!shell.confirmed(stop, true, shell, observed, code));
        }
        assert!(!shell.confirmed(stop, false, shell, Stopped, Some(3)));
        fixture(Build::Shell010, r"E:\another", |alt| {
            assert!(!shell.confirmed(stop, true, inspect(alt).unwrap(), Stopped, Some(3)));
        });
        assert!(shell.confirmed(stop, true, shell, Stopped, Some(3)));
        assert_eq!(shell.plan(Uninstall, Running, Some(0)), Plan::StopFirst);
        assert_eq!(
            shell.plan(Uninstall, Stopped, Some(3)),
            Plan::ConfirmInteractiveRemoval
        );
        assert_eq!(shell.plan(Uninstall, Stopped, Some(0)), Plan::Unavailable);
    })
}

#[test]
fn never_force_active_work_or_treat_pausing_as_disabled() {
    for build in [Build::Shell010, Build::Pack033] {
        fixture(build, DIR, |e| {
            let owned = inspect(e).unwrap();
            for reason in [
                Busy::Transfer,
                Busy::Recording,
                Busy::BackgroundHooks,
                Busy::Other,
            ] {
                for request in [Request::Disable, Request::Enable, Request::Uninstall] {
                    assert_eq!(
                        owned.plan(request, Activity::Busy(reason), Some(3)),
                        Plan::Wait(reason)
                    );
                    assert_eq!(
                        owned.plan(request, Activity::Unavailable, None),
                        Plan::Unavailable
                    );
                }
            }
        });
    }
}

#[test]
fn pack_is_recognized_but_has_no_session_protocol_or_safe_automatic_removal() {
    fixture(Build::Pack033, DIR, |e| {
        let pack = inspect(e).unwrap();
        for r in [Request::Enable, Request::Disable, Request::Status] {
            assert_eq!(pack.plan(r, Activity::Stopped, Some(3)), Plan::Unsupported);
        }
        assert_eq!(
            pack.status(Activity::Stopped, Some(3)).enablement,
            Enablement::Unknown
        );
        assert_eq!(
            pack.plan(Request::Uninstall, Activity::Stopped, None),
            Plan::ManageInWindows
        );
        assert_eq!(
            pack.plan(Request::Uninstall, Activity::Running, None),
            Plan::StopFirst
        );
    });
}
