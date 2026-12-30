//! One request at a time to one shop, at the pace and within the daily count that the database
//! records. A refusal stops the crawl until a person resumes it.

use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use reqwest::{Client, StatusCode, header, redirect};
use sqlx::PgPool;

use super::robots::Robots;
use super::store::{self, Claim};
use crate::masters::http::USER_AGENT;

/// The shortest rest between two requests to a shop.
pub const INTERVAL: Duration = Duration::from_secs(30);
/// The most requests to a shop in one day.
pub const DAILY_LIMIT: i32 = 1_000;
const TIMEOUT: Duration = Duration::from_secs(60);
/// The largest page that is read.
const LARGEST: usize = 10 * 1024 * 1024;
/// How long one reading of robots.txt is used.
const ROBOTS_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// After robots.txt couldn't be read, the shop is left alone for this many intervals.
const BACKOFF: u32 = 20;
/// Words of a page that asks for a person instead of showing a listing.
const CHALLENGES: [&str; 4] = [
    "captcha",
    "challenge-platform",
    "awswaf",
    "just a moment...",
];

fn asks_for_a_person(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    CHALLENGES.iter().any(|word| text.contains(word))
}

/// A response that arrived. Bytes that aren't UTF-8 are replaced, so that a page that asks for
/// a person is still recognised, and `is_utf8` says that nothing else may be read from it.
struct Answer {
    status: StatusCode,
    body: String,
    is_utf8: bool,
}

/// What the shop did with a request.
enum Sent {
    Answered(Answer),
    Refused(String),
}

pub struct ShopClient {
    client: Client,
    pool: PgPool,
    site: &'static str,
    base: String,
    interval: Duration,
    limit: i32,
    robots: Option<(Robots, Instant)>,
    deferred: bool,
    /// A refusal that the database doesn't hold yet. Nothing is asked before it does.
    unrecorded: Option<String>,
}

impl ShopClient {
    pub fn new(
        pool: PgPool,
        site: &'static str,
        base: String,
        interval: Duration,
        limit: i32,
    ) -> anyhow::Result<Self> {
        // As `PoliteClient::new` does; it fails only when a provider is already installed.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::builder()
            .user_agent(USER_AGENT)
            // A redirect would be a second request that no pace or robots.txt was asked about.
            .redirect(redirect::Policy::none())
            .timeout(TIMEOUT)
            // A retry would be a request that no turn was taken for.
            .retry(reqwest::retry::never())
            .build()
            .context("building the HTTP client")?;
        Ok(Self {
            client,
            pool,
            site,
            base,
            interval,
            limit,
            robots: None,
            deferred: false,
            unrecorded: None,
        })
    }

    /// Whether the last page wasn't asked for because the shop couldn't be asked at all: its
    /// listing is still to be visited.
    pub fn deferred(&self) -> bool {
        self.deferred
    }

    /// Records that a page is given up without being asked for, and would be again: whatever the
    /// last page left behind, this one is not deferred.
    pub fn give_up(&mut self) {
        self.deferred = false;
    }

    /// Reads robots.txt if it is due and waits, without taking the turn, until a page could be
    /// asked for, so that what a caller records next is followed by the request at once. `false`
    /// when nothing can be asked now.
    pub async fn ready(&mut self) -> anyhow::Result<bool> {
        loop {
            // Read again when it runs out during the wait: the page is then asked for at once.
            if let Err(error) = self.robots().await {
                tracing::warn!(site = self.site, error = %format!("{error:#}"), "Reading robots.txt failed");
                return Ok(false);
            }
            let due = store::due_in(&self.pool, self.site, self.limit)
                .await
                .context("asking when the shop is due failed")?;
            match due {
                None => return Ok(false),
                Some(Duration::ZERO) => return Ok(true),
                // A turn held for a request under way is given back early.
                Some(wait) => tokio::time::sleep(wait.min(Duration::from_secs(1))).await,
            }
        }
    }

    /// The page at `path`, if robots.txt allows it and the shop gives it.
    pub async fn page(&mut self, path: &str) -> anyhow::Result<String> {
        let robots = self.robots().await;
        // Until the page's own turn is taken, nothing has been asked of it.
        self.deferred = true;
        let robots = robots?;
        if !robots.allows(path) {
            // Its listing can't be visited: it counts as visited, so that the others get a turn.
            self.deferred = false;
            bail!("robots.txt forbids {path}");
        }
        let answer = self.get(path, self.interval.max(robots.delay)).await;
        match answer {
            Ok(answer) if answer.status == StatusCode::OK && answer.is_utf8 => Ok(answer.body),
            Ok(answer) => {
                self.check_challenge(&answer.body).await?;
                // A shop in trouble is left alone for a while.
                if answer.status != StatusCode::OK {
                    self.back_off().await?;
                }
                bail!("{path} answered {} without a page to read", answer.status)
            }
            Err(error) => {
                if !self.deferred {
                    self.back_off().await?;
                }
                Err(error)
            }
        }
    }

    /// The rest after a failure; never shorter than the delay robots.txt asks for.
    async fn back_off(&self) -> anyhow::Result<()> {
        let delay = self
            .robots
            .as_ref()
            .map_or(Duration::ZERO, |(robots, _)| robots.delay);
        store::rest(&self.pool, self.site, (self.interval * BACKOFF).max(delay))
            .await
            .context("recording the pace failed")
    }

    /// Called when a page that arrived couldn't be read: a page that asks for a person is a
    /// refusal too.
    pub async fn check_challenge(&mut self, body: &str) -> anyhow::Result<()> {
        if asks_for_a_person(body) {
            self.stop("the shop answered with a page that asks for a person")
                .await?;
        }
        Ok(())
    }

    async fn robots(&mut self) -> anyhow::Result<Robots> {
        if let Some((robots, read)) = &self.robots
            && read.elapsed() < ROBOTS_FOR
        {
            return Ok(robots.clone());
        }
        // Cleared by `get` once a turn is taken.
        self.deferred = true;
        // The delay it asks for isn't known until it is read.
        let answer = self.get("/robots.txt", self.interval).await;
        let robots = match self.read_robots(answer).await {
            Ok(robots) => robots,
            Err(error) => {
                // Without a turn nothing was asked, so there is nothing to rest from.
                if !self.deferred {
                    self.back_off().await?;
                }
                return Err(error);
            }
        };
        // The next request waits as long as this answer asks.
        store::rest(&self.pool, self.site, self.interval.max(robots.delay))
            .await
            .context("recording the pace failed")?;
        self.robots = Some((robots.clone(), Instant::now()));
        Ok(robots)
    }

    /// A page in place of robots.txt says nothing about what is allowed.
    async fn read_robots(&mut self, answer: anyhow::Result<Answer>) -> anyhow::Result<Robots> {
        let answer = answer?;
        let is_page = answer
            .body
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('<');
        if answer.status == StatusCode::OK && answer.is_utf8 && !is_page {
            return Ok(Robots::parse(&answer.body));
        }
        self.check_challenge(&answer.body).await?;
        let gone = matches!(answer.status, StatusCode::NOT_FOUND | StatusCode::GONE);
        ensure!(
            gone && !asks_for_a_person(&answer.body),
            "robots.txt answered {} without rules",
            answer.status
        );
        Ok(Robots::default())
    }

    /// One request, after waiting for its turn. `rest` is how long the shop is left alone after
    /// the answer.
    async fn get(&mut self, path: &str, rest: Duration) -> anyhow::Result<Answer> {
        if let Some(reason) = self.unrecorded.clone() {
            self.stop(&reason).await?;
            bail!("the crawl of the shop is stopped");
        }
        loop {
            // Until the answer is here the turn is held for as long as the request may take.
            let claim = store::claim(&self.pool, self.site, rest + TIMEOUT, self.limit)
                .await
                .context("asking for a turn failed")?;
            match claim {
                Claim::Go => {
                    self.deferred = false;
                    break;
                }
                Claim::Wait(wait) => tokio::time::sleep(wait).await,
                Claim::Stopped => bail!("the crawl of the shop is stopped"),
                Claim::Spent => bail!("today's requests to the shop are used up"),
            }
        }
        let answer = self.send(path).await;
        // A refusal is recorded before anything else can fail.
        if let Ok(Sent::Refused(reason)) = &answer {
            self.stop(&reason.clone()).await?;
        }
        store::rest(&self.pool, self.site, rest)
            .await
            .context("recording the pace failed")?;
        match answer? {
            Sent::Answered(answer) => Ok(answer),
            Sent::Refused(reason) => bail!("the shop refused: {reason}"),
        }
    }

    async fn send(&self, path: &str) -> anyhow::Result<Sent> {
        let url = format!("{}{path}", self.base);
        let mut response = self
            .client
            .get(&url)
            .send()
            .await
            .with_context(|| format!("asking for {url}"))?;
        let status = response.status();
        let headers = response.headers();
        if matches!(
            status,
            StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS | StatusCode::ACCEPTED
        ) || headers.contains_key("x-amzn-waf-action")
            || headers.contains_key("cf-mitigated")
            || (status.is_redirection()
                && headers
                    .get_all(header::LOCATION)
                    .iter()
                    .any(|to| asks_for_a_person(&String::from_utf8_lossy(to.as_bytes()))))
        {
            return Ok(Sent::Refused(format!("{path} answered {status}")));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .with_context(|| format!("reading {url}"))?
        {
            body.extend_from_slice(&chunk);
            ensure!(
                body.len() <= LARGEST,
                "{url} is larger than {LARGEST} bytes"
            );
        }
        Ok(Sent::Answered(Answer {
            status,
            is_utf8: std::str::from_utf8(&body).is_ok(),
            body: String::from_utf8_lossy(&body).into_owned(),
        }))
    }

    async fn stop(&mut self, reason: &str) -> anyhow::Result<()> {
        tracing::error!(site = self.site, reason, "Stopping the crawl of the shop");
        self.unrecorded = Some(reason.to_owned());
        store::stop(&self.pool, self.site, reason)
            .await
            .context("recording the stop failed")?;
        self.unrecorded = None;
        tracing::info!(site = self.site, "Recording the stop committed");
        Ok(())
    }
}
