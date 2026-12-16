use native_setup::Package;
use std::{io, path::PathBuf};
fn main() -> io::Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [path, dir] = args.as_slice() else { return Err(io::ErrorKind::InvalidInput.into()); };
    let mut pkg = Package::open(path)?.ok_or(io::ErrorKind::InvalidData)?;
    let m = &pkg.manifest;
    if pkg.is_uninstaller() || m.id != "native.hub" || m.version != "0.6.7" ||
        m.arp != "native.Hub.Preview_is1" || m.exe != "Hub.exe" {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let names = pkg.extract(dir, |_|{})?;
    if names != ["Hub.exe", "gpui-apache.txt"] { return Err(io::ErrorKind::InvalidData.into()); }
    Ok(())
}
