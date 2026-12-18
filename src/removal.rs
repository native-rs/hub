//! Wait for the SDK's detached self-removal without blocking Hub's event loop.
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
    first_exit: Option<Instant>,
}

impl Removal {
    pub(crate) fn new(executable: PathBuf, sdk_receipt: Option<PathBuf>) -> Self {
        Self {
            executable,
            sdk_receipt,
            first_exit: None,
        }
    }

    pub(crate) fn waiting(&self) -> bool {
        self.first_exit.is_some()
    }

    pub(crate) fn after_exit(&mut self, success: bool, now: Instant) -> Outcome {
        self.check(success, now, |path| {
            // Access denied or a broken symlink is not evidence that the file is gone.
            matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
        })
    }

    fn check(&mut self, success: bool, now: Instant, missing: impl Fn(&Path) -> bool) -> Outcome {
        if !success {
            return Outcome::Failed;
        }
        let app_gone = missing(&self.executable);
        let Some(receipt) = &self.sdk_receipt else {
            // Legacy and custom wizards have no SDK self-cleanup contract.
            return if app_gone {
                Outcome::Complete
            } else {
                Outcome::Failed
            };
        };
        if app_gone && missing(receipt) {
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
            r.check(true, start, |p| p == Path::new("program")),
            Outcome::Waiting
        );
        assert!(r.waiting());
        assert_eq!(
            r.check(true, start + Duration::from_secs(2), |p| p
                == Path::new("receipt")),
            Outcome::Waiting
        );
        assert_eq!(
            r.check(true, start + Duration::from_secs(3), |_| true),
            Outcome::Complete
        );
    }
    #[test]
    fn timeout_begins_at_exit_not_at_command_start_and_never_renews() {
        let t = Instant::now();
        let mut r = sdk();
        assert_eq!(r.check(true, t, |_| false), Outcome::Waiting);
        assert_eq!(
            r.check(true, t + MAX_WAIT - Duration::from_millis(1), |_| false),
            Outcome::Waiting
        );
        assert_eq!(r.check(true, t + MAX_WAIT, |_| false), Outcome::TimedOut);
        assert_eq!(r.check(true, t + MAX_WAIT, |_| true), Outcome::Complete);
    }
    #[test]
    fn legacy_never_waits_for_or_inspects_a_neighboring_uninstaller() {
        let mut r = Removal::new("program".into(), None);
        for (missing, outcome) in [(false, Outcome::Failed), (true, Outcome::Complete)] {
            assert_eq!(
                r.check(true, Instant::now(), |p| {
                    assert_eq!(p, Path::new("program"));
                    missing
                }),
                outcome
            );
        }
        assert!(!r.waiting());
    }
    #[test]
    fn failed_child_never_yields_false_success() {
        assert_eq!(
            sdk().check(false, Instant::now(), |_| panic!("no probe on failed exit")),
            Outcome::Failed
        );
    }
}
