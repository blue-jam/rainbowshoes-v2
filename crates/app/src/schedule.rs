//! When the worker looks at whether an import is due.

use std::time::Duration;

use tokio::time::Instant;

/// How often the database is asked whether a week has passed.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
/// How long a failed import waits before the next try, to spare the sources.
const RETRY_AFTER: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Default)]
pub struct Schedule {
    not_before: Option<Instant>,
}

impl Schedule {
    pub fn may_check(&self, now: Instant) -> bool {
        self.not_before.is_none_or(|time| now >= time)
    }

    /// The database was asked and no import started.
    pub fn checked(&mut self, now: Instant) {
        self.not_before = Some(now + CHECK_EVERY);
    }

    pub fn finished(&mut self, committed: bool, now: Instant) {
        let wait = if committed { CHECK_EVERY } else { RETRY_AFTER };
        self.not_before = Some(now + wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_worker_checks_at_once() {
        assert!(Schedule::default().may_check(Instant::now()));
    }

    #[test]
    fn a_failed_import_waits_six_hours() {
        let now = Instant::now();
        let mut schedule = Schedule::default();
        schedule.finished(false, now);
        assert!(!schedule.may_check(now + RETRY_AFTER - Duration::from_secs(1)));
        assert!(schedule.may_check(now + RETRY_AFTER));
    }

    #[test]
    fn a_check_or_a_commit_waits_an_hour() {
        let now = Instant::now();
        for mut schedule in [Schedule::default(), Schedule::default()] {
            schedule.checked(now);
            assert!(!schedule.may_check(now + CHECK_EVERY - Duration::from_secs(1)));
            assert!(schedule.may_check(now + CHECK_EVERY));
            schedule.finished(true, now);
            assert!(schedule.may_check(now + CHECK_EVERY));
        }
    }
}
