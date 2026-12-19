//! Verify native-setup v1 identity, not merely the installer filename. The
//! GitHub asset digest is still required: the footer is not a signature.
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};

pub(super) fn matches(file: &std::fs::File, version: &str, installed: bool) -> bool {
    read_manifest(file, installed).is_some_and(|m| {
        m["id"] == "native.shell"
            && m["name"] == "Shell"
            && m["exe"] == "Shell.exe"
            && m["arp"] == "native.Shell_is1"
            && m["dir"] == r"native\Shell"
            && m["version"] == version
            && m["patient"] == true
            && m["register"] == serde_json::json!(["--native-register"])
            && m["unregister"] == serde_json::json!(["--native-unregister"])
            && ["commands", "registry", "keys", "links"].iter().all(|key| {
                m.get(*key)
                    .is_none_or(|value| value.as_array().is_some_and(Vec::is_empty))
            })
            && crate::packages::number(version).is_some()
            && (!installed
                || m["files"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|f| f == "Shell.exe")))
    })
}

pub(super) fn read_manifest(mut f: &std::fs::File, installed: bool) -> Option<serde_json::Value> {
    let end = f.seek(SeekFrom::End(-52)).ok()?;
    let mut footer = [0; 52];
    f.read_exact(&mut footer).ok()?;
    let payload = u64::from_le_bytes(footer[..8].try_into().ok()?);
    let len = u32::from_le_bytes(footer[8..12].try_into().ok()?);
    if &footer[44..] != b"NATIVE\x01\0"
        || len > 4 * 1024 * 1024
        || (payload == 0) != installed
        || payload > 512 * 1024 * 1024
    {
        return None;
    }
    let start = end.checked_sub(len as u64)?.checked_sub(payload)?;
    if start < 2 {
        return None;
    }
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut hash = Sha256::new();
    if std::io::copy(&mut f.by_ref().take(payload), &mut hash).ok()? != payload {
        return None;
    }
    let mut bytes = vec![0; len as usize];
    f.read_exact(&mut bytes).ok()?;
    hash.update(&bytes);
    if hash.finalize()[..] != footer[12..44] {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn installer_and_receipt_are_not_interchangeable() {
        for installed in [false, true] {
            for id in ["native.shell", "native.path"] {
                let mut f = tempfile::tempfile().unwrap();
                let m = serde_json::to_vec(&serde_json::json!({
                    "id":id,"name":"Shell","version":"0.1.0","exe":"Shell.exe","files":["Shell.exe"],
                    "patient":true, "register":["--native-register"], "unregister":["--native-unregister"],
                    "arp":"native.Shell_is1","dir":r"native\Shell"
                })).unwrap();
                let payload = if installed {
                    b"".as_slice()
                } else {
                    b"dummy".as_slice()
                };
                let digest = Sha256::new()
                    .chain_update(payload)
                    .chain_update(&m)
                    .finalize();
                for bytes in [
                    b"MZ".as_slice(),
                    payload,
                    &m,
                    &(payload.len() as u64).to_le_bytes(),
                    &(m.len() as u32).to_le_bytes(),
                    &digest,
                    b"NATIVE\x01\0",
                ] {
                    f.write_all(bytes).unwrap();
                }
                assert_eq!(matches(&f, "0.1.0", installed), id == "native.shell");
                assert!(!matches(&f, "0.1.0", !installed));
                assert!(!matches(&f, "0.1.1", installed));
                f.seek(SeekFrom::Start(2)).unwrap();
                f.write_all(b"X").unwrap();
                assert!(!matches(&f, "0.1.0", installed));
            }
        }
    }
}
