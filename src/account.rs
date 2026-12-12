//! Only Hub's own GitHub credential is read. No secret crosses the WebView boundary.
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        Security::Credentials::*,
    },
    w,
};
use zeroize::Zeroizing;
const KEY: *const u16 = w!("native.Hub.GitHub");
fn valid(s: &str) -> bool {
    s.starts_with("github_pat_")
        && (20..=255).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub fn token() -> Option<Zeroizing<String>> {
    unsafe {
        let mut raw = null_mut();
        if CredReadW(KEY, CRED_TYPE_GENERIC, 0, &mut raw) == 0 || raw.is_null() {
            return None;
        }
        let entry = &*raw;
        let size = entry.CredentialBlobSize as usize;
        let value = if !entry.CredentialBlob.is_null() && (20..=255).contains(&size) {
            let data = std::slice::from_raw_parts(entry.CredentialBlob, size);
            std::str::from_utf8(data)
                .ok()
                .filter(|s| valid(s))
                .map(|s| Zeroizing::new(s.to_owned()))
        } else {
            None
        };
        CredFree(raw.cast());
        value
    }
}
pub fn forget() -> bool {
    unsafe { CredDeleteW(KEY, CRED_TYPE_GENERIC, 0) != 0 }
}

pub fn connect(parent: HWND) -> &'static str {
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: parent,
        pszCaptionText: w!("native. Hub · GitHub"),
        pszMessageText: w!(
            "В поле пароля вставь fine-grained token GitHub с правом Contents: Read-only для native-rs. Hub сохранит его в диспетчере учётных данных Windows. Не вводи пароль GitHub."
        ),
        ..Default::default()
    };
    let mut name = [0u16; 514];
    for (dst, s) in name.iter_mut().zip("native-rs".encode_utf16()) {
        *dst = s
    }
    let mut password = Zeroizing::new([0u16; 256]);
    let mut save = 0;
    let code = unsafe {
        CredUIPromptForCredentialsW(
            &info,
            KEY,
            null(),
            0,
            name.as_mut_ptr(),
            name.len() as u32,
            password.as_mut_ptr(),
            password.len() as u32,
            &mut save,
            CREDUI_FLAGS_ALWAYS_SHOW_UI
                | CREDUI_FLAGS_GENERIC_CREDENTIALS
                | CREDUI_FLAGS_KEEP_USERNAME
                | CREDUI_FLAGS_DO_NOT_PERSIST,
        )
    };
    if code == ERROR_CANCELLED {
        return "Подключение отменено";
    }
    if code != 0 {
        return "Не удалось открыть диалог Windows";
    }
    let end = password
        .iter()
        .position(|&x| x == 0)
        .unwrap_or(password.len());
    let Ok(value) = String::from_utf16(&password[..end]) else {
        return "Неверный формат токена";
    };
    let mut value = Zeroizing::new(value);
    if !valid(&value) {
        return "Нужен fine-grained token GitHub";
    }
    let credential = CREDENTIALW {
        TargetName: KEY.cast_mut(),
        Type: CRED_TYPE_GENERIC,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: name.as_mut_ptr(),
        CredentialBlobSize: value.len() as u32,
        CredentialBlob: value.as_mut_ptr(),
        ..Default::default()
    };
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        "Не удалось сохранить токен"
    } else {
        "Токен сохранён в Windows. Проверь обновления."
    }
}
