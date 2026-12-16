//! Windows-hosted QA only. Keep the published Inno engine and its AppId.
//! Rejected before writes unless the supported current-user installation matches.
//! Does not attempt to roll back unrelated or ambiguous files after backend failure.
use crate::{Manifest, Package, install::{Step, Step::Closing}, win};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    process::Command,
    time::{Duration, Instant},
};

const APP: &str = "native.Hub_is1";
const ASSET: &str = "d10f45b73d07132644027bb30460f8efb5560109cc182c38ece39c5905c730cd";
const HUB: &str = "170a987237ef2be4fcfdfe0df46a28fca1416b913c3364edf06c342c2ec0eefb";
const BACKEND: &str = "HubInnoBackend.exe";
const OWNED: &[&str] = &["Hub.exe","unins000.exe","unins000.dat","gpui-apache.txt"];

fn plain(path:&Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && path.ancestors().all(|p| fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes()&0x400==0))
}
fn one_regular_file(path: &Path) -> bool {
    plain(path) && fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}
fn app_id(path:&Path)->bool {
    // Inno Shared.Struct.pas: 64-byte ID; Setup.UninstallLog.pas: then
    // 128-byte AppId. Family signature only, not a publisher signature.
    let header = (|| {
        let mut b=[0;192];
        File::open(path)?.read_exact(&mut b)?;
        Ok::<_, io::Error>(b)
    })();
    header.is_ok_and(|b| {
        let id_end=b[..64].iter().position(|&x| x==0).unwrap_or(64);
        let app_end=b[64..].iter().position(|&x| x==0).unwrap_or(128);
        &b[..id_end]==b"Inno Setup Uninstall Log (b) 64-bit" && &b[64..64+app_end]==b"native.Hub"
    })
}
fn sha(mut f:&File,h:&str)->bool {
    let mut digest = Sha256::new();
    io::copy(&mut f, &mut digest).is_ok() && format!("{:x}", digest.finalize()) == h
}
fn owned(folder:&Path, version:&str) -> bool {
    let standalone = |k| win::reg_get(APP,k);
    let exe=folder.join("Hub.exe");
    let remover=folder.join("unins000.exe");
    let marker=PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join(r"native\components\native.hub.path");
    standalone("Publisher").as_deref()==Some("native.")
        && standalone("DisplayVersion").as_deref()==Some(version)
        && standalone("InstallLocation").is_some_and(|s| Path::new(&s)==folder)
        && standalone("UninstallString").as_deref()==Some(&format!("\"{}\"",remover.display()))
        && win::reg_get("native.Hub.Preview_is1","InstallLocation").is_none()
        && OWNED.iter().all(|n|one_regular_file(&folder.join(n)))
        && !folder.join("Uninstall.exe").exists()
        && one_regular_file(&marker)
        && fs::read_to_string(marker).is_ok_and(|s| Path::new(s.trim_start_matches('\u{feff}').trim_end())==exe)
        && File::open(&remover).is_ok_and(|mut f| {
            let mut magic=[0,0];
            f.read_exact(&mut magic).is_ok() && &magic==b"MZ"
        })
        && app_id(&folder.join("unins000.dat"))
}
fn idle(folder:&Path) -> bool {
    let until=Instant::now()+Duration::from_secs(5);
    loop {
        if OWNED.iter().all(|n|
            OpenOptions::new().read(true).write(true).share_mode(0).open(folder.join(n)).is_ok()
        ) { return true; }
        if Instant::now() >= until { return false; }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub(crate) fn matches(m:&Manifest) -> bool {
    m.id=="native.hub" && m.arp==APP && m.version=="0.6.7" && m.exe==BACKEND
        && m.dir==r"native\Hub" && m.display=="Hub"
        && m.register.is_empty() && m.unregister.is_empty() && m.commands.is_empty()
        && m.keys.is_empty() && m.registry.is_empty() && m.links.is_empty()
}

pub(crate) fn install(package:&mut Package, folder:&Path, mut progress:impl FnMut(Step))->Result<bool,String> {
    let refuse = "Не удалось подтвердить обычную установку Hub 0.6.6 или 0.6.7. Файлы не изменены.";
    let busy="Hub или один из файлов установки занят. Закрой Hub и повтори. Файлы не изменены.";
    let backend_error="Установщик Inno завершился с ошибкой. Не удалось подтвердить обновление; проверь установку Hub. Автоматический откат не выполнялся.";
    // Independent validation even when the SDK CLI accepted a /dir argument.
    let old = win::reg_get(APP,"DisplayVersion").ok_or(refuse)?;
    if !matches(&package.manifest) || !matches!(old.as_str(),"0.6.6"|"0.6.7") || !owned(folder,&old) { return Err(refuse.into()); }
    progress(Closing);
    if !idle(folder) { return Err(busy.into()); }
    let stage=tempfile::Builder::new().prefix("native-hub-v3-inno-qa-").tempdir()
        .map_err(|_|"Не удалось подготовить временную папку.")?;
    let payload=package.extract(stage.path(),|pct|progress(Step::Copying(pct)))
        .map_err(|_|"Не удалось распаковать установщик.")?;
    let exe=stage.path().join(BACKEND);
    let locked=OpenOptions::new().read(true).share_mode(1).open(&exe).map_err(|_|"Нет установщика Inno.")?;
    if payload != [BACKEND] || !sha(&locked,ASSET) { return Err("Не совпала контрольная сумма установщика.".into()); }
    if !owned(folder,&old) || !idle(folder) { return Err(busy.into()); }
    let mut dir=OsString::from("/DIR=");
    dir.push(folder.as_os_str());
    progress(Step::Replacing);
    // Build new arguments from scratch. Inno lets positive /CLOSEAPPLICATIONS
    // and /RESTARTAPPLICATIONS override negative flags even when both were supplied.
    let status=Command::new(&exe)
        .current_dir(stage.path())
        .args(["/SP-","/VERYSILENT","/SUPPRESSMSGBOXES","/NORESTART","/NOCLOSEAPPLICATIONS",
            "/NOFORCECLOSEAPPLICATIONS","/NORESTARTAPPLICATIONS","/RESTARTEXITCODE=3010"])
        .arg(dir)
        .status()
        .map_err(|_| backend_error)?;
    drop(locked);
    if !status.success() || !owned(folder,"0.6.7")
        || !File::open(folder.join("Hub.exe")).is_ok_and(|f|sha(&f,HUB)) {
        return Err(backend_error.into());
    }
    Ok(false)
}
