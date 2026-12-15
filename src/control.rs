//! Hub owns the Core editor. Windows owns sign-in entries and hotkey arbitration.
use crate::ID;
use native_bridge::{
    autostart::run_command,
    hotkey::{Hotkey, Modifiers, RegisteredHotkey, poll_hotkey_message},
};
use native_contracts::{
    core::{Settings, Theme},
    runtime::{Catalog, Installation},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, ptr::null_mut};
use windows_sys::{Win32::System::Registry::*, w};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Appearance { theme: Theme },
    Notifications { enabled: bool },
    Shortcut { id: String, key: Option<char> },
    Startup { id: String, enabled: bool },
}

type Result<T> = std::result::Result<T, &'static str>;
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const FOREIGN: &str = "В Windows уже есть другая запись автозапуска";
const INVALID: &str = "Не удалось прочитать профиль Core. Настройки сохранены без изменений.";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct Startup {
    name: Vec<u16>,
    value: Vec<u16>,
}
impl Startup {
    fn new(app: &Installation) -> Option<Self> {
        let id = native_contracts::AppId::parse(&app.id).ok()?;
        let id = id.as_str();
        let name = match id {
            "native.clip" => "Buffer",
            "native.srez" => "Srez",
            _ => id,
        };
        let path = app.executable.to_str()?;
        let mut command = run_command(path).ok()?;
        if id == "native.clip" {
            command.push_str(" --background");
        }
        let value = wide(&command);
        if value.len() > 260 {
            return None;
        }
        Some(Self {
            name: wide(name),
            value,
        })
    }
    // Never overwrite or remove a value belonging to another installation.
    fn state(&self) -> Result<bool> {
        let mut data = [0u16; 512];
        let mut bytes = std::mem::size_of_val(&data) as u32;
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                self.name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match code {
            2 => Ok(false),
            0 if data.get(..bytes as usize / 2) == Some(self.value.as_slice()) => Ok(true),
            _ => Err(FOREIGN),
        }
    }
    fn set(&self, enable: bool) -> Result<()> {
        if self.state()? == enable {
            return Ok(());
        }
        let result = unsafe {
            if enable {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN,
                    self.name.as_ptr(),
                    REG_SZ,
                    self.value.as_ptr().cast(),
                    (self.value.len() * 2) as u32,
                )
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, self.name.as_ptr())
            }
        };
        if result != 0 || self.state() != Ok(enable) {
            return Err("Windows не изменила автозапуск");
        }
        Ok(())
    }
}
/// Whether sign-in startup is currently registered for the given Hub executable.
pub fn hub_startup_enabled(executable: &std::path::Path) -> bool {
    let hub = Installation {
        id: ID.into(),
        executable: executable.to_path_buf(),
        name: "Hub".into(),
        enabled: true,
        actions: vec![],
    };
    Startup::new(&hub).is_some_and(|entry| entry.state() == Ok(true))
}
/// Enables sign-in startup for the currently running Hub executable (used after migrating from Stable Hub).
pub fn enable_own_startup() {
    if let Ok(executable) = std::env::current_exe() {
        let hub = Installation {
            id: ID.into(),
            executable,
            name: "Hub".into(),
            enabled: true,
            actions: vec![],
        };
        if let Some(entry) = Startup::new(&hub) {
            let _ = entry.set(true);
        }
    }
}
/// Invoked by the Hub uninstaller. Other applications retain their own sign-in choices.
pub fn remove_own_startup() {
    if let Ok(executable) = std::env::current_exe() {
        let hub = Installation {
            id: ID.into(),
            executable,
            name: "Hub".into(),
            enabled: true,
            actions: vec![],
        };
        if let Some(entry) = Startup::new(&hub) {
            let _ = entry.set(false);
        }
    }
}

fn register(key: char) -> Result<RegisteredHotkey> {
    let chord = Hotkey {
        id: key as i32,
        vk: key as u32,
        modifiers: Modifiers {
            alt: true,
            ctrl: true,
            ..Default::default()
        },
    };
    RegisteredHotkey::register(0, chord)
        .map_err(|_| "Сочетание занято в Windows. Выбери другую клавишу.")
}

#[derive(Default)]
pub struct Control {
    settings: Settings,
    broken: bool,
    held: BTreeMap<String, RegisteredHotkey>,
}
impl Control {
    pub fn sync(&mut self, c: &Catalog) -> bool {
        let read = c.read_core();
        let broken = read.is_err();
        let settings = read.unwrap_or_default();
        let old = self.held.len();
        let changed = self.settings != settings || self.broken != broken;
        self.broken = broken;
        self.settings = settings;
        let active = |id: &str| c.enabled(ID) && c.find(id).is_some_and(|a| a.enabled);
        self.held.retain(|id, h| {
            self.settings
                .shortcuts
                .get(id)
                .is_some_and(|k| *k as i32 == h.id())
                && active(id)
        });
        let released = self.held.len() != old;
        for (id, key) in &self.settings.shortcuts {
            if !self.held.contains_key(id)
                && active(id)
                && let Ok(h) = register(*key)
            {
                self.held.insert(id.clone(), h);
            }
        }
        changed || released || self.held.len() != old
    }
    pub fn has_keys(&self) -> bool {
        !self.held.is_empty()
    }
    pub fn pressed(&self) -> Option<String> {
        while let Some(code) = poll_hotkey_message(0) {
            if let Some((id, _)) = self.held.iter().find(|(_, h)| h.id() == code) {
                return Some(id.clone());
            }
        }
        None
    }
    pub fn state(&self, apps: &[Installation]) -> Value {
        let startup: BTreeMap<_, _> = apps
            .iter()
            .map(|app| (&app.id, Startup::new(app).and_then(|s| s.state().ok())))
            .collect();
        json!({"settings":self.settings,"broken":self.broken,"startup":startup,"active":self.held.keys().collect::<Vec<_>>()})
    }
    pub fn theme(&self) -> Theme {
        self.settings.shared.theme
    }
    pub fn change(&mut self, c: &Catalog, change: Change) -> Result<()> {
        let mut next = self.settings.clone();
        let mut acquired = None;
        match change {
            Change::Startup { id, enabled } => {
                let app = c.find(&id).ok_or("Приложение не установлено")?;
                if id == ID && std::env::current_exe().ok().as_ref() != Some(&app.executable) {
                    return Err("В каталоге зарегистрирована другая версия Hub");
                }
                return Startup::new(&app)
                    .ok_or("Не удалось определить путь запуска")?
                    .set(enabled);
            }
            Change::Appearance { theme } => next.shared.theme = theme,
            Change::Notifications { enabled } => next.shared.notifications = enabled,
            Change::Shortcut { id, key } => {
                if key.is_some() && (!c.enabled(ID) || !c.find(&id).is_some_and(|app| app.enabled))
                {
                    return Err("Сначала включи связь с приложением");
                }
                next.bind_installed(c, &id, key)
                    .map_err(|_| "Сочетание занято или недоступно")?;
                if let Some(key) = key {
                    if self.held.get(&id).is_some_and(|h| h.id() == key as i32) {
                        return Ok(());
                    }
                    acquired = Some((id, register(key)?));
                }
            }
        }
        if self.broken {
            return Err(INVALID);
        }
        c.write_core(&self.settings, &next)
            .map_err(|_| "Настройки изменились или недоступны. Повтори действие.")?;
        if let Some((id, h)) = acquired {
            self.held.insert(id, h);
        }
        self.sync(c);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_preserves_clip_background_and_disallows_extra_arguments() {
        let mut app = Installation {
            id: "native.clip".into(),
            executable: r"C:\Мои программы\Buffer.exe".into(),
            enabled: true,
            name: "Clip".into(),
            actions: vec![],
        };
        let s = Startup::new(&app).unwrap();
        assert_eq!(s.name, wide("Buffer"));
        assert_eq!(
            s.value,
            wide("\"C:\\Мои программы\\Buffer.exe\" --background")
        );
        app.executable = "C:\\Buffer.exe\" --other".into();
        assert!(Startup::new(&app).is_none());
    }
    #[test]
    fn ui_cannot_supply_a_command() {
        assert!(
            serde_json::from_str::<Change>(
                r#"{"kind":"startup","id":"native.run","enabled":true,"cmd":"calc"}"#
            )
            .is_err()
        );
    }
}
