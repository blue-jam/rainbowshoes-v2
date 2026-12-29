//! When the masters are due to be imported, and when the worker looks.

use std::time::Duration;

use tokio::time::Instant;

use crate::masters::http::PoliteClient;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// The shortest time between two imports.
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// After this long an import runs even if the dump hasn't changed, so that Wikidata's new works
/// arrive while dumps are paused.
const LONGEST: Duration = Duration::from_secs(35 * 24 * 60 * 60);
/// How often the worker asks whether an import is due.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
/// How long a failed import waits before the next try. A try downloads the whole dump.
const RETRY_AFTER: Duration = DAY;

/// The import that started last.
#[derive(Clone, Copy, Debug)]
pub struct Attempt {
    /// Since it ended, or since it started if it never said how it ended.
    pub age: Duration,
    pub committed: bool,
}

/// The import that committed last.
#[derive(Clone, Debug)]
pub struct Commit {
    pub age: Duration,
    /// Of the dump it read.
    pub dump_version: Option<String>,
}

/// What the database records about earlier imports.
#[derive(Clone, Debug, Default)]
pub struct History {
    pub latest: Option<Attempt>,
    pub committed: Option<Commit>,
}

/// What the record says, before asking about the dump.
#[derive(Debug, PartialEq, Eq)]
pub enum Due {
    Now,
    NotYet,
    /// Only if the dump is no longer this one.
    IfDumpDiffersFrom(Option<String>),
}

/// An attempt that failed, was killed or is still running counts for a day: each one downloads the
/// whole dump.
pub fn due(history: &History) -> Due {
    if history
        .latest
        .is_some_and(|latest| !latest.committed && latest.age < RETRY_AFTER)
    {
        return Due::NotYet;
    }
    let Some(last) = &history.committed else {
        return Due::Now;
    };
    if last.age >= LONGEST {
        Due::Now
    } else if last.age < WEEK {
        Due::NotYet
    } else {
        Due::IfDumpDiffersFrom(last.dump_version.clone())
    }
}

/// Asks about the dump only when the record leaves it open.
pub async fn is_due(due: Due, client: &PoliteClient, dump: &str) -> bool {
    let read = match due {
        Due::Now => return true,
        Due::NotYet => return false,
        Due::IfDumpDiffersFrom(version) => version,
    };
    match client.version(dump).await {
        Ok(version) => Some(version) != read,
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "Asking about the dump failed");
            false
        }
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
    use axum::Router;
    use axum::http::header;
    use axum::routing::get;

    use super::*;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    fn committed(days: u32) -> History {
        History {
            latest: Some(Attempt {
                age: DAY * days,
                committed: true,
            }),
            committed: Some(Commit {
                age: DAY * days,
                dump_version: Some("one".to_owned()),
            }),
        }
    }

    #[test]
    fn an_import_is_due_weekly_for_a_new_dump_and_monthly_regardless() {
        assert_eq!(due(&History::default()), Due::Now);
        assert_eq!(due(&committed(6)), Due::NotYet);
        for days in [7, 34] {
            let read = Some("one".to_owned());
            assert_eq!(due(&committed(days)), Due::IfDumpDiffersFrom(read));
        }
        assert_eq!(due(&committed(35)), Due::Now);
    }

    #[test]
    fn an_attempt_without_a_commit_waits_a_day_also_after_a_restart() {
        for mut history in [History::default(), committed(40)] {
            history.latest = Some(Attempt {
                age: DAY - HOUR,
                committed: false,
            });
            assert_eq!(due(&history), Due::NotYet);
            history.latest = Some(Attempt {
                age: DAY,
                committed: false,
            });
            assert_eq!(due(&history), Due::Now);
        }
    }

    #[tokio::test]
    async fn a_dump_is_new_when_its_version_differs() {
        let app = Router::new()
            .route("/tagged", get(|| async { [(header::ETAG, "one")] }))
            .route("/dated", get(|| async { [(header::LAST_MODIFIED, "one")] }))
            .route("/silent", get(|| async {}));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = PoliteClient::new(Duration::ZERO).unwrap();
        let ask = async |due, path: &str| is_due(due, &client, &format!("{base}{path}")).await;
        let read = |version: &str| Due::IfDumpDiffersFrom(Some(version.to_owned()));
        for path in ["/tagged", "/dated"] {
            assert!(!ask(read("one"), path).await, "{path}");
            assert!(ask(read("two"), path).await, "{path}");
            assert!(ask(Due::IfDumpDiffersFrom(None), path).await, "{path}");
        }
        // No answer is no reason to download.
        assert!(!ask(read("one"), "/silent").await);
        assert!(!ask(read("one"), "/missing").await);
        assert!(ask(Due::Now, "/missing").await);
        assert!(!ask(Due::NotYet, "/tagged").await);
    }

    #[test]
    fn a_new_worker_checks_at_once() {
        assert!(Schedule::default().may_check(Instant::now()));
    }

    #[test]
    fn a_failed_import_waits_a_day() {
        let now = Instant::now();
        let mut schedule = Schedule::default();
        schedule.finished(false, now);
        assert!(!schedule.may_check(now + RETRY_AFTER - Duration::from_secs(1)));
        assert!(schedule.may_check(now + RETRY_AFTER));
    }

    #[test]
    fn a_check_or_a_commit_waits_an_hour() {
        let now = Instant::now();
        let early = now + CHECK_EVERY - Duration::from_secs(1);
        let mut schedule = Schedule::default();
        schedule.checked(now);
        assert!(!schedule.may_check(early));
        assert!(schedule.may_check(now + CHECK_EVERY));
        let mut schedule = Schedule::default();
        schedule.finished(true, now);
        assert!(!schedule.may_check(early));
        assert!(schedule.may_check(now + CHECK_EVERY));
    }
}
