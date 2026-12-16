from pathlib import Path
import shutil
import sys
sdk=Path(sys.argv[1])
setup=sdk/"crates/native-setup"
shutil.copyfile(Path("assets/mark.ico"), setup/"assets/setup.ico")
shutil.copyfile(Path("scripts/qa-hub-v3-stable/backend.rs"), setup/"src/hub_inno_qa.rs")
p=setup/"src/lib.rs"
s=p.read_text(encoding="utf-8")
p.write_text(s.replace("#[cfg(windows)]\npub mod install;", "#[cfg(windows)]\nmod hub_inno_qa;\n#[cfg(windows)]\npub mod install;"),encoding="utf-8")
p=setup/"src/install.rs"
s=p.read_text(encoding="utf-8")
i=s.index("pub fn install(")
j=s.index("/// Starts the installed application.",i)
# Reuse the Win32 V3 view and SDK PE packer; never run the native-setup
# file replacement or OS integration backend in this candidate.
s=s[:i]+"""pub fn install(package:&mut Package, folder:&Path, progress:impl FnMut(Step))->Result<bool,String>{
    crate::hub_inno_qa::install(package, folder, progress)
}
pub fn uninstall(_: &Manifest, _: &Path, _: impl FnMut(Step)) -> Result<(),String>{
    Err("Для удаления Hub используй прежний деинсталлятор в Установленных приложениях.".into())
}
"""+s[j:]
start=s.index("fn link(")
end=s.index("pub fn log(")
s=s[:start]+s[end:]
start=s.index("fn replace(")
end=s.index("/// Installs or updates.",start)
s=s[:start]+s[end:]
s=s.replace("Link, Manifest, Package, Place, pack_uninstaller, relative, win","Manifest, Package, relative, win")
s=s.replace("    time::Duration,\n","")
s=s.replace('const STAGING: &str = ".native-setup";\n','')
s=s.replace("dir.join(&manifest.exe).is_file()", 'dir.join("Hub.exe").is_file()')
s=s.replace("folder.join(relative(&manifest.exe).unwrap_or_default())", 'folder.join("Hub.exe")')
p.write_text(s.replace("Manifest, Package, relative, win","Manifest, Package, relative, win"),encoding="utf-8")
# V3 refuses to parse the installed Inno uninstaller as an SDK payload.
p=setup/"Cargo.toml"
s=p.read_text(encoding="utf-8")
p.write_text(s.replace("[target.'cfg(windows)'.dependencies]\n","[target.'cfg(windows)'.dependencies]\ntempfile.workspace = true\n"),encoding="utf-8")
