//! Wait for verified unregistration and any SDK self-removal without blocking Hub.
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_WAIT: Duration = Duration::from_secs(15);

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    Waiting,
    Complete,
    Failed,
    TimedOut,
}

pub(crate) struct Removal {
    pub(crate) executable: PathBuf,
    // Captured at launch from the exact validated native-setup receipt, never inferred afterwards.
    sdk_receipt: Option<PathBuf>,
    // Exact Windows Installed Apps key accepted and captured before launching the remover.
    registration: Option<Vec<u16>>,
    first_exit: Option<Instant>,
}

impl Removal {
    pub(crate) fn new(executable: PathBuf, sdk_receipt: Option<PathBuf>) -> Self {
        Self {
            executable,
            sdk_receipt,
            registration: None,
            first_exit: None,
        }
    }

    pub(crate) fn waiting(&self) -> bool {
        self.first_exit.is_some()
    }

    pub(crate) fn with_windows_registration(mut self, key: Vec<u16>) -> Self {
        self.registration = Some(key);
        self
    }

    pub(crate) fn after_exit(&mut self, success: bool, now: Instant) -> Outcome {
        if !success {
            return Outcome::Failed;
        }
        #[cfg(windows)]
        let registration_absent = self
            .registration
            .as_ref()
            .is_none_or(|key| crate::versions::registration_absent(key));
        #[cfg(not(windows))]
        let registration_absent = self.registration.is_none();
        self.check(true, now, registration_absent, |path| {
            // Access denied or a broken symlink is not evidence that the file is gone.
            matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
        })
    }

    fn check(
        &mut self,
        success: bool,
        now: Instant,
        registration_absent: bool,
        missing: impl Fn(&Path) -> bool,
    ) -> Outcome {
        if !success {
            return Outcome::Failed;
        }
        let app_gone = missing(&self.executable);
        if self.sdk_receipt.is_none() && self.registration.is_none() {
            return if app_gone {
                Outcome::Complete
            } else {
                Outcome::Failed
            };
        }
        if app_gone && registration_absent && self.sdk_receipt.as_deref().is_none_or(missing) {
            return Outcome::Complete;
        }
        let since = *self.first_exit.get_or_insert(now);
        if now.duration_since(since) >= MAX_WAIT {
            Outcome::TimedOut
        } else {
            Outcome::Waiting
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sdk() -> Removal {
        Removal::new("program".into(), Some("receipt".into()))
    }
    #[test]
    fn no_success_until_both_owned_files_are_gone() {
        let start = Instant::now();
        let mut r = sdk();
        assert!(!r.waiting());
        assert_eq!(
            r.check(true, start, true, |p| p == Path::new("program")),
            Outcome::Waiting
        );
        assert!(r.waiting());
        assert_eq!(
            r.check(true, start + Duration::from_secs(2), true, |p| p
                == Path::new("receipt")),
            Outcome::Waiting
        );
        assert_eq!(
            r.check(true, start + Duration::from_secs(3), true, |_| true),
            Outcome::Complete
        );
    }
    #[test]
    fn timeout_begins_at_exit_not_at_command_start_and_never_renews() {
        let t = Instant::now();
        let mut r = sdk();
        assert_eq!(r.check(true, t, true, |_| false), Outcome::Waiting);
        assert_eq!(
            r.check(true, t + MAX_WAIT - Duration::from_millis(1), true, |_| {
                false
            }),
            Outcome::Waiting
        );
        assert_eq!(
            r.check(true, t + MAX_WAIT, true, |_| false),
            Outcome::TimedOut
        );
        assert_eq!(
            r.check(true, t + MAX_WAIT, true, |_| true),
            Outcome::Complete
        );
    }
    #[test]
    fn legacy_never_waits_for_or_inspects_a_neighboring_uninstaller() {
        let mut r = Removal::new("program".into(), None);
        for (missing, outcome) in [(false, Outcome::Failed), (true, Outcome::Complete)] {
            assert_eq!(
                r.check(true, Instant::now(), true, |p| {
                    assert_eq!(p, Path::new("program"));
                    missing
                }),
                outcome
            );
        }
        assert!(!r.waiting());
    }
    #[test]
    fn exact_record_and_application_must_both_disappear() {
        let start = Instant::now();
        let mut r = Removal::new("program".into(), None).with_windows_registration(vec![0]);
        assert_eq!(r.check(true, start, false, |_| true), Outcome::Waiting);
        assert_eq!(
            r.check(true, start + Duration::from_secs(2), true, |_| false),
            Outcome::Waiting
        );
        assert_eq!(
            r.check(true, start + Duration::from_secs(3), true, |_| true),
            Outcome::Complete
        );
        let mut r = Removal::new("program".into(), None).with_windows_registration(vec![0]);
        assert_eq!(r.check(true, start, false, |_| true), Outcome::Waiting);
        assert_eq!(
            r.check(true, start + MAX_WAIT, false, |_| true),
            Outcome::TimedOut
        );
    }

    #[test]
    fn failed_child_never_yields_false_success() {
        assert_eq!(
            sdk().check(false, Instant::now(), false, |_| panic!(
                "no probe on failed exit"
            )),
            Outcome::Failed
        );
    }
}
