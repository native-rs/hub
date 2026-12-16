//! Hub lifecycle policy v1. This is a decision, NOT a command executor.
//! No process scan, startup edits, launch at discovery or settings writes.
//! The caller owns Windows file locks, registry enumeration and post-probes.
//! See docs/lifecycle.md for the evidence boundary.

/// Independent of an installation's folder, ARP display name or update channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Build {
    Shell010,
    Pack033,
}

struct Pin {
    id: &'static str,
    version: &'static str,
    key: &'static str,
    exe: &'static str,
    app_hash: &'static str,
    receipt_hash: &'static str,
}

impl Build {
    fn pin(self) -> Pin {
        match self {
            Self::Shell010 => Pin {
                id: "native.shell",
                version: "0.1.0",
                key: "native.Shell_is1",
                exe: "Shell.exe",
                app_hash: "9e0df09e8dcc8a6f2a4a750aa69bd18d0f138da426f5cffd2ef2722710aeec2c",
                receipt_hash: "905844ccbfaf2560b3871e062907937d224cdde47194eabfb8b1ece3863ad005",
            },
            Self::Pack033 => Pin {
                id: "native.pack",
                version: "0.3.3",
                key: "native.Pack.Preview_is1",
                exe: "Pack.exe",
                app_hash: "8548e6a27abef28f61f6f0070dc62ecf3533468e8b1a30330f56a70d84d09134",
                receipt_hash: "774d7918c332c570ad60e1594cc3af855d9829a4a0b03caf9bb50d6df8436474",
            },
        }
    }
}

/// Exactly one candidate for the selected component across families and views.
/// An unknown or inaccessible registry view is NOT an empty view.
#[derive(Clone, Copy)]
pub struct Registration<'a> {
    pub key: &'a str,
    pub version: &'a str,
    pub location: &'a str,
    pub icon: &'a str,
    pub publisher: &'a str,
    pub uninstall: &'a str,
    pub quiet_uninstall: &'a str,
}

/// Observations, never deserialized from a manifest or registry string.
#[derive(Clone, Copy)]
pub struct Evidence<'a> {
    pub id: &'a str,
    pub registrations: &'a [Registration<'a>],
    /// False on *any* enumeration error, other scope, unpinned handle,
    /// reparse ancestor, hardlink, or inaccessible entry.
    pub complete_and_locked: bool,
    /// Exact UTF-8 path from this component's .path marker.
    pub marker: &'a str,
    /// Final ordinary DOS paths and whole-file SHA-256 from the held handles.
    pub program: &'a str,
    pub program_sha256: &'a str,
    pub receipt: &'a str,
    pub receipt_sha256: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    OutsideCatalog,
    OtherInstaller,
    UnsupportedBuild,
    Ambiguous,
    Locator,
    Fingerprint,
}

/// Read-only metadata; callers cannot manufacture a matched installation by
/// parsing an externally supplied plan. Reinspect before **every** handoff.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owned<'a> {
    build: Build,
    program: &'a str,
    receipt: &'a str,
}

fn local_directory(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 4 || b.len() > 32700 || !b[0].is_ascii_alphabetic() || &b[1..3] != b":\\" {
        return false;
    }
    s[3..].split('\\').all(|part| {
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.contains(['/', ':', '*', '?', '"', '<', '>', '|'])
            && !part.chars().any(char::is_control)
            && !matches!(
                stem.as_str(),
                "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
            )
            && !["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix)
                    .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
            })
    })
}

pub fn inspect(e: Evidence<'_>) -> Result<Owned<'_>, Refusal> {
    let build = match e.id {
        "native.shell" => Build::Shell010,
        "native.pack" => Build::Pack033,
        "native.path" | "native.srez" | "native.flow" | "native.clip" | "native.hub"
        | "native.run" | "native.shift" | "native.ctrl" | "native.peek" | "native.find"
        | "native.disk" => return Err(Refusal::UnsupportedBuild),
        _ => return Err(Refusal::OutsideCatalog),
    };
    let [row] = e.registrations else {
        return Err(Refusal::Ambiguous);
    };
    if !e.complete_and_locked {
        return Err(Refusal::Ambiguous);
    }
    let pin = build.pin();
    if row.key != pin.key || row.publisher != "native." {
        return Err(Refusal::OtherInstaller);
    }
    if row.version != pin.version || e.id != pin.id {
        return Err(Refusal::UnsupportedBuild);
    }

    let dir = row.location;
    if !local_directory(dir)
        || e.program != format!(r"{dir}\{}", pin.exe)
        || e.marker != e.program
        || row.icon != e.program
        || e.receipt != format!(r"{dir}\Uninstall.exe")
        || row.uninstall != format!("\"{}\"", e.receipt)
        || row.quiet_uninstall != format!("\"{}\" /silent", e.receipt)
    {
        return Err(Refusal::Locator);
    }
    if !e.program_sha256.eq_ignore_ascii_case(pin.app_hash)
        || !e.receipt_sha256.eq_ignore_ascii_case(pin.receipt_hash)
    {
        return Err(Refusal::Fingerprint);
    }
    Ok(Owned {
        build,
        program: e.program,
        receipt: e.receipt,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Transfer,
    Recording,
    BackgroundHooks,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Running,
    Stopped,
    Busy(Busy),
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enablement {
    Enabled,
    Disabled,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub activity: Activity,
    pub enablement: Enablement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Status,
    Enable,
    Disable,
    Uninstall,
}

/// No shell text, arbitrary flags, process-id dispatch, or /silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    CheckSession,
    EnableSession,
    DisableSession,
    ConfirmInteractiveRemoval,
    AlreadySatisfied,
    Wait(Busy),
    StopFirst,
    ManageInWindows,
    Unsupported,
    Unavailable,
}

impl Plan {
    pub fn session_argument(self) -> Option<&'static str> {
        match self {
            Self::CheckSession => Some("--status"),
            Self::EnableSession => Some("--enable"),
            Self::DisableSession => Some("--disable"),
            _ => None,
        }
    }
}

impl<'a> Owned<'a> {
    pub fn build(self) -> Build {
        self.build
    }
    pub fn program(self) -> &'a str {
        self.program
    }
    pub fn receipt(self) -> &'a str {
        self.receipt
    }

    /// The caller checks the exact process image for this installation and
    /// session. Shell --status alone cannot distinguish a different copy.
    pub fn status(self, observed: Activity, status_exit: Option<i32>) -> Status {
        use Activity::*;
        use Enablement::*;
        let enablement = match (self.build, observed, status_exit) {
            (Build::Shell010, Running, Some(0)) => Enabled,
            (Build::Shell010, Stopped, Some(3)) => Disabled,
            _ => Unknown,
        };
        Status {
            activity: observed,
            enablement,
        }
    }

    /// Status is a separate, explicit, read-only action. A stop request only
    /// starts a transition; do not report success until confirmed().
    pub fn plan(self, request: Request, observed: Activity, status_exit: Option<i32>) -> Plan {
        use Plan::*;
        if request == Request::Status {
            return if self.build == Build::Shell010 {
                CheckSession
            } else {
                Unsupported
            };
        }
        match observed {
            Activity::Busy(reason) => return Wait(reason),
            Activity::Unavailable => return Unavailable,
            _ => {}
        }
        if self.build == Build::Pack033 {
            return match (request, observed) {
                (Request::Uninstall, Activity::Stopped) => ManageInWindows,
                (Request::Uninstall, _) => StopFirst,
                _ => Unsupported,
            };
        }
        match (request, self.status(observed, status_exit).enablement) {
            (_, Enablement::Unknown) => Unavailable,
            (Request::Disable, Enablement::Enabled) => DisableSession,
            (Request::Enable, Enablement::Disabled) => EnableSession,
            (Request::Uninstall, Enablement::Disabled) => ConfirmInteractiveRemoval,
            (Request::Uninstall, _) => StopFirst,
            _ => AlreadySatisfied,
        }
    }

    /// Re-probe after a request. --enable stays alive during the session;
    /// --disable must return success *and* the exact process must be gone.
    pub fn confirmed(
        self,
        plan: Plan,
        command_ok: bool,
        fresh: Self,
        observed: Activity,
        status_exit: Option<i32>,
    ) -> bool {
        command_ok
            && self == fresh
            && matches!(
                (plan, fresh.status(observed, status_exit).enablement),
                (Plan::DisableSession, Enablement::Disabled)
                    | (Plan::EnableSession, Enablement::Enabled)
            )
    }
}

#[cfg(test)]
mod tests;
