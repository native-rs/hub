//! Opt-in smoke on a disposable hosted Windows machine. Never runs as a normal unit test.
use super::{sdk_cleanup_receipt, uninstaller};
use crate::removal::{Outcome, Removal};
use native_contracts::runtime::Catalog;
use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

#[test]
#[ignore = "Downloads a real historical installer; hosted CI only"]
fn real_run_sdk_cleanup_then_explicit_reinstall() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let tmp = std::path::PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap());
    let setup = tmp.join("hub-qa-run-0.2.1.exe");
    use sha2::{Digest, Sha256};
    let mut sha = Sha256::new();
    std::io::copy(&mut std::fs::File::open(&setup).unwrap(), &mut sha).unwrap();
    assert_eq!(
        format!("{:x}", sha.finalize()),
        "5ec47343a6de262a6fa92d21bd74bac061063fe49ac1d8e8d981366d6eaded81"
    );
    let qa = tempfile::tempdir_in(&tmp).unwrap();
    let dir = qa.path().join("Run cleanup fixture");
    let catalog = Catalog::current().unwrap();
    assert!(catalog.find("native.run").is_none(), "not a clean runner");
    assert!(
        super::read(
            &super::uninstall_key("native.Run.Preview"),
            "InstallLocation"
        )
        .is_none()
    );
    let install = || {
        assert!(
            Command::new(&setup)
                .arg("/silent")
                .arg(format!("/dir={}", dir.display()))
                .status()
                .unwrap()
                .success()
        );
        let app = catalog.find("native.run").expect("registered Run");
        assert_eq!(app.executable, dir.join("Run.exe"));
        assert_eq!(super::version(&app).as_deref(), Some("0.2.1"));
        app
    };
    let remove_and_wait = |app: &native_contracts::runtime::Installation| {
        let (program, args) = uninstaller(app).unwrap();
        assert_eq!(program, dir.join("Uninstall.exe"));
        let receipt = sdk_cleanup_receipt(app, &program, args).expect("known exact SDK receipt");
        assert_eq!(receipt, program);
        // Same launch -> process result -> completion guard called by the Hub controller.
        let mut state = Removal::new(app.executable.clone(), Some(receipt));
        assert!(
            Command::new(&program)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
        let t = Instant::now();
        let mut pending = false;
        loop {
            match state.after_exit(true, Instant::now()) {
                Outcome::Waiting => {
                    pending = true;
                    std::thread::sleep(Duration::from_millis(50));
                }
                Outcome::Complete => break,
                other => panic!("unexpected cleanup state: {other:?}"),
            }
        }
        assert!(pending, "fixture did not exercise the detached cleanup");
        assert!(!Path::new(&program).exists());
        assert!(!app.executable.exists());
        eprintln!(
            "Hub removal returned complete after {} ms; observed pending={pending}",
            t.elapsed().as_millis()
        );
    };
    let old = install();
    let keep = dir.join("user-owned.txt");
    std::fs::write(&keep, b"preserve").unwrap();
    remove_and_wait(&old);
    assert_eq!(std::fs::read(&keep).unwrap(), b"preserve");
    // Simulates a new explicit user action; the production controller never retries an install.
    let new = install();
    std::thread::sleep(Duration::from_secs(3));
    assert!(new.executable.is_file() && dir.join("Uninstall.exe").is_file());
    remove_and_wait(&new);
    assert_eq!(std::fs::read(&keep).unwrap(), b"preserve");
}
