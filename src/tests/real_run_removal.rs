//! Opt-in smoke on a disposable hosted Windows machine. Never runs as a normal unit test.
use super::{sdk_cleanup_receipt, uninstaller};
use crate::removal::Outcome;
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
        let (mut child, mut state) = super::start_removal(app, &program, args)
            .expect("exact ARP still owns the same registered remover")
            .unwrap();
        assert!(child.wait().unwrap().success());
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

#[derive(serde::Deserialize)]
struct UninstallFixture {
    case: String,
    asset: String,
    digest: String,
    component: String,
    arp: String,
    version: String,
    family: String,
}

fn wait_for_exit(mut child: std::process::Child, name: &str) -> std::process::ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if let Some(result) = child.try_wait().unwrap() {
            return result;
        }
        if Instant::now() >= deadline {
            let _ = child.kill(); // exact installer/remover child of this test only
            let _ = child.wait();
            panic!("{name} did not finish in 90s");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "Removes SHA-pinned official products on a disposable hosted Windows machine only"]
fn real_published_component_removal() {
    use crate::packages::check_file;
    use std::{fs, path::PathBuf};
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(
        std::env::var("GITHUB_REPOSITORY").as_deref(),
        Ok("native-rs/hub")
    );
    let case = std::env::var("HUB_REMOVAL_FIXTURE").unwrap();
    let fixtures: Vec<UninstallFixture> =
        serde_json::from_str(include_str!("../../scripts/fixtures/removal.json")).unwrap();
    let fixture = fixtures.iter().find(|f| f.case == case).unwrap();
    let tmp = PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap());
    let setup = tmp.join(&fixture.asset);
    let valid = check_file(&setup, fs::metadata(&setup).unwrap().len(), &fixture.digest).unwrap();
    let c = Catalog::current().unwrap();
    let key = super::uninstall_key(&fixture.arp);
    assert!(c.find(&fixture.component).is_none());
    assert!(
        super::read_optional(&key, "UninstallString")
            .unwrap()
            .is_none()
    );

    let (install_args, remover, remove_args): (&[&str], &str, &[&str]) =
        match fixture.family.as_str() {
            "nsis" => (&["/S"], "Uninstall.exe", &["/S"]),
            "inno" => (
                &["/VERYSILENT", "/NORESTART", "/SUPPRESSMSGBOXES"],
                "unins000.exe",
                &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"],
            ),
            "sdk" => (&["/silent"], "Uninstall.exe", &["/silent"]),
            _ => panic!("Unknown official installer family"),
        };
    let installed = Command::new(&setup).args(install_args).spawn().unwrap();
    drop(valid);
    assert!(wait_for_exit(installed, &fixture.asset).success());
    let app = c
        .find(&fixture.component)
        .expect("Catalog did not see official fixture");
    assert_eq!(
        super::version(&app).as_deref(),
        Some(fixture.version.as_str())
    );
    let location = PathBuf::from(
        super::read_optional(&key, "InstallLocation")
            .unwrap()
            .unwrap(),
    );
    let state_dir =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("native/components");
    fs::create_dir_all(&state_dir).unwrap();
    let foreign = state_dir.join("native.note.off");
    let had_foreign = foreign.is_file();
    if !had_foreign {
        fs::File::create_new(&foreign).unwrap();
        fs::write(&foreign, b"preserve another component's choice").unwrap();
    }
    let foreign_before = fs::read(&foreign).unwrap();
    let note = location.join("qa-user-notes.txt");
    fs::File::create_new(&note).unwrap();
    fs::write(&note, b"preserve ordinary user data").unwrap();

    let (program, args) = uninstaller(&app).unwrap_or_else(|| {
        panic!(
            "no verified remover for {case}: {:?} / {:?}",
            super::read_optional(&key, "UninstallString"),
            super::read_optional(&key, "QuietUninstallString")
        )
    });
    assert_eq!(program, location.join(remover));
    assert_eq!(args, remove_args);
    let (child, mut state) = super::start_removal(&app, &program, args)
        .expect("official registration changed or official remover bytes mismatched")
        .unwrap();
    assert!(wait_for_exit(child, remover).success());
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match state.after_exit(true, Instant::now()) {
            Outcome::Waiting if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Outcome::Complete => break,
            other => panic!("unexpected removal state: {other:?}"),
        }
    }
    assert!(
        super::read_optional(&key, "UninstallString")
            .unwrap()
            .is_none()
    );
    assert!(!app.executable.exists());
    assert_eq!(fs::read(note).unwrap(), b"preserve ordinary user data");
    assert_eq!(fs::read(foreign).unwrap(), foreign_before);
    eprintln!(
        "PASS: {} {} {} uninstaller registered and verified by Hub, own exe removed, ARP cleared, user content and another component preserved",
        fixture.component, fixture.version, fixture.family
    );
}
