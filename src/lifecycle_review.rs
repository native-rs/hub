//! Opt-in discovery spike. No process launches, writes or actions built from ARP.
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};

use native_contracts::lifecycle::{Build, Evidence, Refusal, Registration, Request, Activity, Plan};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, INVALID_HANDLE_VALUE, HANDLE},
    Storage::FileSystem::*,
    System::{Com::CoTaskMemFree, Registry::*},
    UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath},
};

const MAX_APP: u64 = 256 * 1024 * 1024;
const MAX_RECEIPT: u64 = 32 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

struct Target {
    id: &'static str,
    keys: &'static [&'static str],
    dir: &'static str,
    exe: &'static str,
}
fn target(id: &str) -> Option<Target> {
    Some(match id {
        "native.pack" => Target {
            id: "native.pack", keys: &["native.Pack.Preview_is1", "native.Pack_is1"],
            dir: r"Pack Preview", exe: "Pack.exe",
        },
        "native.shell" => Target {
            id: "native.shell", keys: &["native.Shell_is1", "native.Shell.Preview_is1"],
            dir: "Shell", exe: "Shell.exe",
        },
        _ => return None,
    })
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

fn local_app_data() -> Result<PathBuf> {
    let mut raw = null_mut();
    let result = unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, null_mut(), &mut raw) };
    if result < 0 || raw.is_null() {
        return Err("Папка текущего пользователя недоступна");
    }
    let path = unsafe {
        // SHGetKnownFolderPath returns a COM-owned NUL-terminated string.
        let mut len = 0;
        while len < 32768 && *raw.add(len) != 0 { len += 1; }
        let path = (len < 32768).then(|| OsString::from_wide(std::slice::from_raw_parts(raw, len)));
        CoTaskMemFree(raw.cast());
        path
    }.ok_or("Некорректная папка текущего пользователя")?;
    let path = PathBuf::from(path);
    if std::env::var_os("LOCALAPPDATA").is_none_or(|value| Path::new(&value) != path) {
        return Err("Профиль Hub и папка текущего пользователя не совпадают");
    }
    Ok(path)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Row {
    key: &'static str,
    fields: [String; 6],
}
impl Row {
    fn evidence(&self) -> Registration<'_> {
        let [version, location, icon, publisher, uninstall, quiet_uninstall] = &self.fields;
        Registration { key: self.key, version, location, icon, publisher, uninstall, quiet_uninstall }
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) { unsafe { RegCloseKey(self.0) }; }
}
fn read_field(key: HKEY, name: &str) -> Result<String> {
    let mut buffer = vec![0u16; 32768];
    let mut len = (buffer.len() * 2) as u32;
    let field = wide(OsStr::new(name));
    let rc = unsafe {
        RegGetValueW(key, null(), field.as_ptr(), RRF_RT_REG_SZ | RRF_NOEXPAND,
            null_mut(), buffer.as_mut_ptr().cast(), &mut len)
    };
    if rc != 0 || len % 2 != 0 {
        return Err("Не удалось прочитать все поля установки");
    }
    let units = buffer.get(..len as usize / 2)
        .and_then(|b| b.strip_suffix(&[0]))
        .filter(|b| !b.contains(&0))
        .ok_or("Некорректное поле установки")?;
    String::from_utf16(units).map_err(|_| "Некорректное поле установки")
}

fn arp(hive: HKEY, view: u32, name: &'static str) -> Result<Option<Key>> {
    let key = wide(OsStr::new(&format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{name}")));
    let mut handle = null_mut();
    let rc = unsafe { RegOpenKeyExW(hive, key.as_ptr(), 0, KEY_QUERY_VALUE | view, &mut handle) };
    match rc {
        0 => Ok(Some(Key(handle))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        _ => Err("Не удалось проверить обе области регистрации Windows"),
    }
}

fn registrations(t: &Target) -> Result<Vec<Row>> {
    let mut rows = vec![];
    for &name in t.keys {
        let mut projections = [None, None];
        for (i, view) in [KEY_WOW64_32KEY, KEY_WOW64_64KEY].into_iter().enumerate() {
            if arp(HKEY_LOCAL_MACHINE, view, name)?.is_some() {
                return Err("Есть установка или запись не только текущего пользователя");
            }
            if let Some(key) = arp(HKEY_CURRENT_USER, view, name)? {
                let [version, location, icon, publisher, uninstall, quiet] = [
                    "DisplayVersion", "InstallLocation", "DisplayIcon", "Publisher",
                    "UninstallString", "QuietUninstallString",
                ].map(|field| read_field(key.0, field));
                projections[i] = Some(Row { key: name, fields: [version?, location?, icon?, publisher?, uninstall?, quiet?] });
            }
        }
        // HKCU\Software\...\Uninstall is a shared WOW64 key. Require identical
        // observations in BOTH projections; never infer aliasing across hives.
        let [a,b] = projections;
        if a != b {
            return Err("Проекции регистрации Windows не совпадают");
        }
        if let Some(row) = a { rows.push(row); }
    }
    Ok(rows)
}

fn info(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION> {
    let mut result = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle() as HANDLE, &mut result) } == 0 {
        Err("Не удалось прочитать идентичность файла")
    } else {
        Ok(result)
    }
}

fn serial(i: &BY_HANDLE_FILE_INFORMATION) -> [u32;3] {
    [i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow]
}
fn length(i: &BY_HANDLE_FILE_INFORMATION) -> u64 {
    (u64::from(i.nFileSizeHigh) << 32) | u64::from(i.nFileSizeLow)
}
fn local_final_path(file: &File, expected: &Path) -> bool {
    let mut buf = vec![0u16; 32768];
    let n = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle() as HANDLE,
        buf.as_mut_ptr(), buf.len() as u32, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS) } as usize;
    if n == 0 || n >= buf.len() { return false; }
    let final_path = OsString::from_wide(&buf[..n]);
    final_path.to_str().and_then(|p| p.strip_prefix(r"\\?\"))
        .is_some_and(|p| expected.to_str() == Some(p))
}

fn lock(path: &Path, dir: bool) -> Result<File> {
    let w = wide(path.as_os_str());
    let share = FILE_SHARE_READ;
    let flags = FILE_FLAG_OPEN_REPARSE_POINT | if dir { FILE_FLAG_BACKUP_SEMANTICS } else { 0 };
    let access = if dir { FILE_READ_ATTRIBUTES } else { FILE_GENERIC_READ };
    let handle = unsafe { CreateFileW(w.as_ptr(), access, share, null(), OPEN_EXISTING, flags, null_mut()) };
    if handle == INVALID_HANDLE_VALUE {
        return Err("Не удалось открыть файл или папку без совместной записи");
    }
    let file = unsafe { File::from_raw_handle(handle as _) };
    let m = info(&file)?;
    if !local_final_path(&file, path)
        || (m.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != dir
        || m.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (!dir && m.nNumberOfLinks != 1)
    {
        return Err("Не подтверждён локальный путь или у файла несколько ссылок");
    }
    Ok(file)
}

fn ancestors(folder: &Path, locks: &mut Vec<File>) -> Result<()> {
    let mut parts = folder.components();
    let drive = match parts.next() {
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)) => p.as_os_str(),
        _ => return Err("Ожидается локальный диск текущего пользователя"),
    };
    if parts.next() != Some(Component::RootDir) || parts.any(|part| !matches!(part, Component::Normal(_))) {
        return Err("Некорректный путь установки");
    }
    let root = PathBuf::from(drive).join(r"\");
    // GetDriveTypeW: DRIVE_FIXED = 3. Remote or removable mounts are not evidence.
    if unsafe { GetDriveTypeW(wide(root.as_os_str()).as_ptr()) } != 3 {
        return Err("Проверка поддерживает только локальный фиксированный диск");
    }
    let paths = folder.ancestors().collect::<Vec<_>>();
    for dir in paths.into_iter().rev().filter(|p| p.is_absolute()) {
        locks.push(lock(dir, true)?);
    }
    Ok(())
}

fn read_size(file: &File, max: u64) -> Result<BY_HANDLE_FILE_INFORMATION> {
    let before = info(file)?;
    if length(&before) == 0 || length(&before) > max {
        return Err("Размер файла не допускается проверкой");
    }
    Ok(before)
}

fn recheck(file: &File, before: &BY_HANDLE_FILE_INFORMATION, count: u64) -> Result<()> {
    let after = info(file)?;
    if serial(before) != serial(&after) || after.nNumberOfLinks != 1
        || length(before) != count || length(&after) != count
        || after.ftLastWriteTime.dwHighDateTime != before.ftLastWriteTime.dwHighDateTime
        || after.ftLastWriteTime.dwLowDateTime != before.ftLastWriteTime.dwLowDateTime {
        Err("Файл изменился во время проверки")
    } else {
        Ok(())
    }
}

fn hash(mut file: &File, max: u64) -> Result<String> {
    let before = read_size(file,max)?;
    let mut digest = Sha256::new();
    let count = io::copy(&mut file.by_ref().take(max + 1), &mut digest)
        .map_err(|_| "Не удалось прочитать весь файл")?;
    recheck(file,&before,count)?;
    Ok(format!("{:x}", digest.finalize()))
}

fn marker(mut file: &File) -> Result<String> {
    let before = read_size(file, 131072)?;
    let mut value = String::new();
    let count = file.by_ref().take(131073).read_to_string(&mut value)
        .map_err(|_| "Маркер установки не является UTF-8")?;
    recheck(file,&before,count as u64)?;
    Ok(value)
}

fn map(err: Refusal) -> &'static str {
    match err {
        Refusal::Ambiguous => "Установка неоднозначна",
        Refusal::OtherInstaller => "Этот установщик не поддерживается проверкой",
        Refusal::UnsupportedBuild => "Для этой версии нет проверенного отпечатка",
        Refusal::Locator => "Программа, маркер и регистрация не совпадают",
        Refusal::Fingerprint => "Контрольные суммы программы или деинсталлятора не совпадают",
        Refusal::OutsideCatalog => "Программа не входит в пробную проверку",
    }
}

fn inspect(t: &Target) -> Result<Value> {
    let rows = registrations(t)?;
    let [row] = rows.as_slice() else {
        return Err(if rows.is_empty() {
            "Подтверждённая регистрация не найдена"
        } else {
            "Windows видит больше одного варианта установки"
        });
    };
    let observed = row.evidence();
    if observed.key != t.keys[0] {
        return Err("Этот установщик не поддерживается проверкой");
    }
    let root = local_app_data()?;
    // Deliberately limited to the exact default per-user directories. No
    // opening InstallLocation, DisplayIcon, or any uninstall string.
    let folder = root.join(r"Programs\native").join(t.dir);
    let components = root.join(r"native\components");
    let app = folder.join(t.exe);
    let remover = folder.join("Uninstall.exe");
    let marker_path = components.join(format!("{}.path",t.id));
    if folder.to_str() != Some(observed.location) {
        return Err("Эта проверка пока поддерживает только стандартную папку");
    }

    let mut dirs = Vec::new();
    ancestors(&folder, &mut dirs)?;
    ancestors(&components, &mut dirs)?;
    let locked_app = lock(&app,false)?;
    let locked_remover = lock(&remover,false)?;
    let locked_marker = lock(&marker_path,false)?;
    let marker = marker(&locked_marker)?;
    let program_sha256 = hash(&locked_app,MAX_APP)?;
    let receipt_sha256 = hash(&locked_remover,MAX_RECEIPT)?;
    if registrations(t)? != rows {
        return Err("Регистрация изменилась во время проверки");
    }
    let observed = [observed];
    let owned = native_contracts::lifecycle::inspect(Evidence {
        id:t.id, registrations:&observed, complete_and_locked:true, marker:&marker,
        program:app.to_str().ok_or("Некорректное имя программы")?, program_sha256:&program_sha256,
        receipt:remover.to_str().ok_or("Некорректное имя деинсталлятора")?, receipt_sha256:&receipt_sha256,
    }).map_err(map)?;

    // No executable, including --status, is launched by this read-only spike.
    // The returned proof is presentation only, never an authorization for a command.
    let status_capability = owned.plan(Request::Status, Activity::Unavailable, None) == Plan::CheckSession;
    let integration = if owned.build() == Build::Pack033 {
        match fs::symlink_metadata(components.join("native.pack.off")) {
            Ok(m) if m.is_file() && std::os::windows::fs::MetadataExt::file_attributes(&m)
                & FILE_ATTRIBUTE_REPARSE_POINT == 0 => "Связь отключена",
            Err(e) if e.kind() == io::ErrorKind::NotFound => "Маркер отключения связи не найден",
            _ => "Связь не проверена",
        }
    } else {
        "Не применяется к сеансу Shell"
    };
    let removal = match owned.build() {
        Build::Shell010 => "Не разрешено: статус сеанса не проверен",
        Build::Pack033 => "Только через «Установленные приложения» Windows",
    };
    Ok(json!({"identity":"Файлы и регистрация совпали","version":row.fields[0],
        "activity":if status_capability {"Сеансовый протокол есть, статус не запускался"} else {"Нет проверяемого протокола"},
        "enablement":if status_capability {"Не определено"} else {"Не поддерживается"},
        "integration":integration,"removal":removal}))
}

pub fn report(id: &str) -> Value {
    target(id).and_then(|t| match inspect(&t) {
        Ok(report) => Some(report),
        Err(reason) => Some(json!({
            "identity":reason, "activity":"Не проверялась",
            "enablement":"Не определено", "integration":"Не проверена",
            "removal":"Только через «Установленные приложения» Windows",
        })),
    }).unwrap_or(Value::Null)
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_two_pinned_pilot_ids_are_read() {
        for denied in ["native.hub","native.path","native.srez","native.flow","other","native.pack\\.."] {
            assert!(report(denied).is_null());
        }
    }

    #[test]
    #[ignore = "only exact public package fixtures on an isolated hosted Windows runner"]
    fn hosted_receipts() {
        assert_eq!(std::env::var("RUNNER_ENVIRONMENT").as_deref(), Ok("github-hosted"));
        let shell = report("native.shell");
        let pack = report("native.pack");
        println!("Shell observation: {shell}");
        println!("Pack observation: {pack}");
        assert_eq!(shell["version"], "0.1.0");
        assert_eq!(shell["enablement"], "Не определено");
        assert_eq!(shell["removal"], "Не разрешено: статус сеанса не проверен");
        assert_eq!(pack["version"], "0.3.3");
        assert_eq!(pack["enablement"], "Не поддерживается");
        assert_eq!(pack["removal"], "Только через «Установленные приложения» Windows");
    }

    #[test]
    #[ignore = "only exact public package fixture with a deliberately broken marker on hosted Windows"]
    fn hosted_broken_marker() {
        assert_eq!(std::env::var("RUNNER_ENVIRONMENT").as_deref(), Ok("github-hosted"));
        let result = report("native.shell");
        println!("Refused observation: {result}");
        assert_eq!(result["identity"], "Программа, маркер и регистрация не совпадают");
        assert!(result["version"].is_null());
        assert_eq!(result["enablement"], "Не определено");
    }
}
