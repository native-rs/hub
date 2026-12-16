"""Pin-specific QA overlay. It cannot be used as a general packaging recipe."""
from pathlib import Path
import shutil
import sys

sdk = Path(sys.argv[1])
shutil.copyfile(Path("assets/mark.ico"), sdk / "crates/native-setup/assets/setup.ico")
p = sdk / "crates/native-setup/src/install.rs"
s = p.read_text(encoding="utf-8")
def swap(old, new):
    global s
    assert s.count(old) == 1, old[:100]
    s = s.replace(old, new, 1)
swap('const STAGING: &str = ".native-setup";\n','')
start = s.index('    progress(Step::Closing);\n    let was_running')
end = s.index('    progress(Step::Replacing);',start)
s = s[:start] + s[end:]
i = s.index('/// Installs or updates.')
s = s[:i] + '''
fn qa_idle(exe: &Path) -> bool {
    use std::{io::ErrorKind, os::windows::fs::{MetadataExt, OpenOptionsExt}, path::{Component, Prefix}, time::Instant};
    if !exe.is_absolute()
        || !matches!(exe.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || exe.components().any(|c| matches!(c, Component::ParentDir))
        || exe.ancestors().any(|p| match std::fs::symlink_metadata(p) {
            Ok(m) => m.file_attributes() & 0x400 != 0,
            Err(e) => e.kind() != ErrorKind::NotFound,
        })
    {
        return false;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(exe) {
            Ok(_) => return true,
            Err(e) if e.kind() == ErrorKind::NotFound => return true,
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => return false,
        }
    }
}

''' + s[i:]
guard = r'''    if manifest.id != "native.hub" || manifest.arp != "native.Hub.Preview_is1"
        || manifest.exe != "Hub.exe" || manifest.dir != r"native\Hub Preview" {
        return Err("Доступна только тестовая сборка Hub Preview.".into());
    }
    let exe = folder.join("Hub.exe");
    if win::reg_get("native.Hub_is1", "InstallLocation").is_some() {
        return Err("Обычная установка Hub не изменена.".into());
    }
    if let Some(known) = win::reg_get(&manifest.arp, "InstallLocation") {
        let marker = local("LOCALAPPDATA").join(r"native\components\native.hub.path");
        if Path::new(&known) != folder || !exe.is_file() || !folder.join(UNINSTALLER).is_file()
            || !std::fs::read_to_string(marker).is_ok_and(|text| Path::new(text.trim_start_matches('\u{feff}').trim_end()) == exe)
        {
            return Err("Не удалось подтвердить прежнюю установку Hub Preview.".into());
        }
    } else if std::fs::read_dir(folder).is_ok_and(|d| d.count() != 0) {
        return Err("Для новой установки нужна пустая папка.".into());
    }
    progress(Step::Closing);
    if !qa_idle(&exe) {
        return Err("Закрой Hub и повтори установку. Установленные файлы не изменены.".into());
    }
'''
swap('    std::fs::create_dir_all(folder).map_err(disk)?;', guard+'    std::fs::create_dir_all(folder).map_err(disk)?;')
swap('    let staging = folder.join(STAGING);\n    let _ = std::fs::remove_dir_all(&staging);','    let staging = tempfile::Builder::new().prefix(".hub-v3-qa-").tempdir_in(folder).map_err(disk)?;')
swap('.extract(&staging,', '.extract(staging.path(),')
swap('replace(&staging.join(&relative), &target)', 'replace(&staging.path().join(&relative), &target)')
swap('    let _ = std::fs::remove_dir_all(&staging);','    drop(staging);')
swap('    Ok(was_running)','    Ok(false)')
swap('    if win::close_programs(folder, manifest.patient).is_err() {','    if !qa_idle(&exe) {')
swap('    let _ = std::fs::remove_dir_all(folder.join(STAGING));\n','')
# Do not leave an unused destructive Windows helper or report it was tested.
p.write_text(s,encoding="utf-8")
p=sdk/"crates/native-setup/src/win.rs"
s=p.read_text(encoding="utf-8")
assert s.count("struct Owned(HANDLE);")==1
s=s[:s.index('struct Owned(HANDLE);')].rstrip()+'\n'
s=s.replace("os::windows::ffi::{OsStrExt, OsStringExt}", "os::windows::ffi::OsStrExt").replace("path::{Path, PathBuf}", "path::Path").replace("core::{BOOL, Interface, PCWSTR, PWSTR}", "core::{Interface, PCWSTR}")
for a,b in [('        Foundation::{','        Storage::EnhancedStorage'),('            Diagnostics::ToolHelp::{','            Registry::{'),('            Threading::{','        },\n        UI::Shell::PropertiesSystem')]:
    start=s.index(a);s=s[:start]+s[s.index(b,start):]
s=s[:s.index('        UI::{')]+'''        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{Interface, PCWSTR},
''' +s[s.index('};\n\nfn wide'):]
p.write_text(s,encoding="utf-8")
p=sdk/"crates/native-setup/Cargo.toml"
s=p.read_text(encoding="utf-8")
p.write_text(s.replace("[target.'cfg(windows)'.dependencies]\n","[target.'cfg(windows)'.dependencies]\ntempfile.workspace = true\n"),encoding="utf-8")
