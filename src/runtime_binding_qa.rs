//! Temporary cross-repository QA client for exact independently tested native setup payloads.
use native_bridge::integration_binding::{Binding, Outcome, Owner, synchronize};
use native_contracts::runtime::Catalog;
use std::io;

fn released_fixture(id: &str) -> Option<(Owner, &'static str)> {
    // These are installed EXE bytes, not a version assumption or two mutable release links.
    // Clip run 50470191596 build / exact payload gate 50471382743; Srez 50470196269.
    match id {
        "native.clip" => Some((
            Owner::Clip,
            "958b12e4fb67547b9551a90feb091327b5aa2c9c704321315af85914256c7d6f",
        )),
        "native.srez" => Some((
            Owner::Srez,
            "f8d8ea153cab3318c0b0e31f253892e68c7be7927ac6a4c589303f7fd03db4a2",
        )),
        _ => None,
    }
}

fn message(enabled: bool, result: Outcome) -> &'static str {
    match (enabled, result) {
        (false, Outcome::Applied(Binding::NotOwned)) => {
            "Связь отключена. Системная клавиша отпущена."
        }
        (true, Outcome::Applied(Binding::Owned)) => "Связь включена. Системная клавиша активна.",
        (true, Outcome::Applied(Binding::NotOwned)) => {
            "Связь включена. Системная клавиша не назначена."
        }
        (false, Outcome::Deferred) => "Связь отключена. Клавиша будет проверена при запуске.",
        (true, Outcome::Deferred) => "Связь включена. Клавиша будет проверена при запуске.",
        (false, _) => "Связь отключена. Состояние системной клавиши не подтверждено.",
        (true, _) => "Связь включена. Состояние системной клавиши не подтверждено.",
    }
}

pub(crate) fn set(catalog: &Catalog, id: &str, enabled: bool) -> io::Result<&'static str> {
    let Some((owner, expected_sha)) = released_fixture(id) else {
        return super::perform(
            catalog,
            super::Command::Link {
                id: id.into(),
                enabled,
            },
        );
    };
    let before = catalog.find(id).ok_or(io::ErrorKind::NotFound)?;
    catalog.set_enabled(id, enabled)?;
    if catalog.read_integration_enabled(id)? != enabled {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    let current = catalog
        .find(id)
        .filter(|a| a.executable == before.executable);
    let Some((app, _hold)) = current.and_then(|app| {
        let hold = super::versions::checked_runtime_owner(&app, id, expected_sha)?;
        Some((app, hold))
    }) else {
        // Older stable builds keep exactly the ordinary catalogue-only behavior.
        return Ok(if enabled {
            "Связь включена. Системная клавиша управляется в приложении."
        } else {
            "Связь отключена. Системная клавиша управляется в приложении."
        });
    };
    if catalog.read_integration_enabled(id)? != enabled {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    let outcome = synchronize(owner, &app.executable, enabled);
    if catalog.read_integration_enabled(id)? != enabled {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    Ok(message(enabled, outcome))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_real_ack_reports_the_key_released() {
        let off = |o| message(false, o);
        assert!(off(Outcome::Applied(Binding::NotOwned)).contains("отпущена"));
        for other in [
            Outcome::Applied(Binding::Owned),
            Outcome::Conflict,
            Outcome::Unconfirmed,
            Outcome::Deferred,
            Outcome::Unsupported,
        ] {
            assert!(!off(other).contains("отпущена"));
        }
        assert!(!message(true, Outcome::Applied(Binding::NotOwned)).contains("активна"));
        assert!(released_fixture("native.shell").is_none());
    }
}
