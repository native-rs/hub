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

#[test]
#[ignore = "Permanently removes two known fixtures from the disposable hosted Windows machine"]
fn real_inno_and_nsis_registered_cmds_preserve_nonparticipants() {
    use sha2::{Digest, Sha256};
    use std::{fs, path::PathBuf};
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let tmp = PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap());
    let c = Catalog::current().unwrap();
    let owner_dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("native/components");
    fs::create_dir_all(&owner_dir).unwrap();
    let unrelated = owner_dir.join("native.clip.off");
    fs::File::create_new(&unrelated).unwrap();
    fs::write(&unrelated, b"preserve another component's choice").unwrap();
    for (id, key, version, asset, hash, flags, remove, expect_args) in [
        (
            "native.flow",
            "native.Flow",
            "0.3.5",
            "hub-qa-inno-flow.exe",
            "9f7ed6cb7732208442e45754f13cd592ad52acf5207b560c4e1167a52ed84623",
            &["/VERYSILENT", "/NORESTART", "/SUPPRESSMSGBOXES"][..],
            "unins000.exe",
            &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"][..],
        ),
        (
            "native.run",
            "native.Run.Preview",
            "0.2.0",
            "hub-qa-nsis-run.exe",
            "f1175b841e39b190cdc14f0158a590db3af989a3b16ec1cdf8cc7917ecf9bcad",
            &["/S"][..],
            "Uninstall.exe",
            &["/S"][..],
        ),
    ] {
        let reg = super::uninstall_key(key);
        assert!(c.find(id).is_none());
        assert!(
            super::read_optional(&reg, "UninstallString")
                .unwrap()
                .is_none()
        );
        let setup = tmp.join(asset);
        let mut sha = Sha256::new();
        std::io::copy(&mut fs::File::open(&setup).unwrap(), &mut sha).unwrap();
        assert_eq!(format!("{:x}", sha.finalize()), hash);
        assert!(Command::new(setup).args(flags).status().unwrap().success());
        let app = c
            .find(id)
            .expect("genuine installer did not register its app");
        assert_eq!(super::version(&app).as_deref(), Some(version));
        let folder = app.executable.parent().unwrap();
        let data = folder.join("qa-user-notes.txt");
        fs::File::create_new(&data).unwrap();
        fs::write(&data, b"preserve ordinary user data").unwrap();
        let (program, args) = uninstaller(&app).expect("registered same-family remover");
        assert_eq!(program, folder.join(remove));
        assert_eq!(args, expect_args);
        let (mut child, _) = super::start_removal(&app, &program, args)
            .expect("validated before launch")
            .unwrap();
        assert!(child.wait().unwrap().success());
        let deadline = Instant::now() + Duration::from_secs(30);
        while (app.executable.exists()
            || super::read_optional(&reg, "UninstallString")
                .unwrap()
                .is_some())
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!app.executable.exists());
        assert!(
            super::read_optional(&reg, "UninstallString")
                .unwrap()
                .is_none()
        );
        assert_eq!(fs::read(data).unwrap(), b"preserve ordinary user data");
        eprintln!(
            "PASS {id} {version}: machine registration selected {remove}, removed own product, retained user content"
        );
        assert_eq!(fs::read(&unrelated).unwrap(), b"preserve another component's choice");
    }
    fs::remove_file(unrelated).unwrap();
}
