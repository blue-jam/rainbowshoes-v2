//! One request at a time to one shop, at the pace and within the daily count that the database
//! records. A refusal stops the crawl until a person resumes it.

use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use reqwest::{Client, StatusCode, redirect};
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

/// A page that arrived.
struct Answer {
    status: StatusCode,
    body: String,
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
        })
    }

    /// Whether the last page wasn't asked for because the shop couldn't be asked at all: its
    /// listing is still to be visited.
    pub fn deferred(&self) -> bool {
        self.deferred
    }

    /// The page at `path`, if robots.txt allows it and the shop gives it.
    pub async fn page(&mut self, path: &str) -> anyhow::Result<String> {
        self.deferred = true;
        let robots = self.robots().await?;
        ensure!(robots.allows(path), "robots.txt forbids {path}");
        self.deferred = false;
        let answer = self.get(path, self.interval.max(robots.delay)).await?;
        if answer.status != StatusCode::OK {
            self.check_challenge(&answer.body).await?;
            bail!("{path} answered {}", answer.status);
        }
        Ok(answer.body)
    }

    /// Called when a page that arrived couldn't be read: a page that asks for a person is a
    /// refusal too.
    pub async fn check_challenge(&self, body: &str) -> anyhow::Result<()> {
        let body = body.to_ascii_lowercase();
        if CHALLENGES.iter().any(|word| body.contains(word)) {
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
        // The delay it asks for isn't known until it is read.
        let answer = self.get("/robots.txt", self.interval).await;
        let robots = match self.read_robots(answer).await {
            Ok(robots) => robots,
            Err(error) => {
                store::rest(&self.pool, self.site, self.interval * BACKOFF)
                    .await
                    .context("recording the pace failed")?;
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
    async fn read_robots(&self, answer: anyhow::Result<Answer>) -> anyhow::Result<Robots> {
        let answer = answer?;
        let is_page = answer.body.trim_start().starts_with('<');
        match answer.status {
            StatusCode::NOT_FOUND | StatusCode::GONE => Ok(Robots::default()),
            StatusCode::OK if !is_page => Ok(Robots::parse(&answer.body)),
            status => {
                if is_page {
                    self.check_challenge(&answer.body).await?;
                }
                bail!("robots.txt answered {status} without rules")
            }
        }
    }

    /// One request, after waiting for its turn. `rest` is how long the shop is left alone after
    /// the answer.
    async fn get(&self, path: &str, rest: Duration) -> anyhow::Result<Answer> {
        loop {
            // Until the answer is here the turn is held for as long as the request may take.
            let claim = store::claim(&self.pool, self.site, rest + TIMEOUT, self.limit)
                .await
                .context("asking for a turn failed")?;
            match claim {
                Claim::Go => break,
                Claim::Wait(wait) => tokio::time::sleep(wait).await,
                Claim::Stopped => bail!("the crawl of the shop is stopped"),
                Claim::Spent => bail!("today's requests to the shop are used up"),
            }
        }
        let answer = self.send(path).await;
        // A refusal is recorded before anything else can fail.
        if let Ok(Sent::Refused(reason)) = &answer {
            self.stop(reason).await?;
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
            body: String::from_utf8(body).with_context(|| format!("{url} is not UTF-8"))?,
        }))
    }

    async fn stop(&self, reason: &str) -> anyhow::Result<()> {
        tracing::error!(site = self.site, reason, "Stopping the crawl of the shop");
        store::stop(&self.pool, self.site, reason)
            .await
            .context("recording the stop failed")?;
        tracing::info!(site = self.site, "Recording the stop committed");
        Ok(())
    }
}
