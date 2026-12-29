//! When the masters are due to be imported, and when the worker looks.

use std::time::{Duration, SystemTime};

use tokio::time::Instant;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// The shortest time between two imports.
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// After this long an import runs even if the dump hasn't changed, so that Wikidata's new works
/// arrive while dumps are paused.
const LONGEST: Duration = Duration::from_secs(35 * 24 * 60 * 60);
/// How often the worker asks whether an import is due.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
/// How long a failed import waits before the next try, to spare the sources.
const RETRY_AFTER: Duration = Duration::from_secs(6 * 60 * 60);

/// What the age of the last import says, before asking about the dump.
pub enum Due {
    Now,
    NotYet,
    /// Only if the dump changed after this time.
    IfDumpChangedAfter(SystemTime),
}

/// `last` is when an import last committed. A time ahead of `now` counts as just done.
pub fn due(last: Option<SystemTime>, now: SystemTime) -> Due {
    let Some(last) = last else { return Due::Now };
    let age = now.duration_since(last).unwrap_or_default();
    if age >= LONGEST {
        Due::Now
    } else if age < WEEK {
        Due::NotYet
    } else {
        // A day's margin for a dump published while the last import was reading the old one.
        Due::IfDumpChangedAfter(last - DAY)
    }
}

#[derive(Default)]
pub struct Schedule {
    not_before: Option<Instant>,
}

impl Schedule {
    pub fn may_check(&self, now: Instant) -> bool {
        self.not_before.is_none_or(|time| now >= time)
    }

    /// An import turned out not to be due.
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

    fn aged(days: u32) -> Due {
        let last = SystemTime::UNIX_EPOCH + DAY * 100;
        due(Some(last), last + DAY * days)
    }

    #[test]
    fn an_import_is_due_weekly_for_a_new_dump_and_monthly_regardless() {
        assert!(matches!(due(None, SystemTime::UNIX_EPOCH), Due::Now));
        assert!(matches!(aged(6), Due::NotYet));
        for days in [7, 34] {
            let Due::IfDumpChangedAfter(time) = aged(days) else {
                panic!("{days} days");
            };
            assert_eq!(time, SystemTime::UNIX_EPOCH + DAY * 99);
        }
        assert!(matches!(aged(35), Due::Now));
    }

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
