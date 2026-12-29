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
/// Words of a page that asks for a person instead of showing a listing.
const CHALLENGES: [&str; 4] = [
    "captcha",
    "challenge-platform",
    "awswaf",
    "Just a moment...",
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
        })
    }

    /// The page at `path`, if robots.txt allows it and the shop gives it.
    pub async fn page(&mut self, path: &str) -> anyhow::Result<String> {
        let robots = self.robots().await?;
        ensure!(robots.allows(path), "robots.txt forbids {path}");
        let answer = self.get(path, self.interval.max(robots.delay)).await?;
        ensure!(
            answer.status == StatusCode::OK,
            "{path} answered {}",
            answer.status
        );
        Ok(answer.body)
    }

    /// Called when a page that arrived couldn't be read: a page that asks for a person is a
    /// refusal too.
    pub async fn check_challenge(&self, body: &str) -> anyhow::Result<()> {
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
        let answer = self.get("/robots.txt", self.interval).await?;
        let robots = match answer.status {
            StatusCode::OK => Robots::parse(&answer.body),
            StatusCode::NOT_FOUND | StatusCode::GONE => Robots::default(),
            status => bail!("robots.txt answered {status}"),
        };
        // The next request waits as long as this answer asks.
        store::rest(&self.pool, self.site, self.interval.max(robots.delay))
            .await
            .context("recording the pace failed")?;
        self.robots = Some((robots.clone(), Instant::now()));
        Ok(robots)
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
        store::rest(&self.pool, self.site, rest)
            .await
            .context("recording the pace failed")?;
        match answer? {
            Sent::Answered(answer) => Ok(answer),
            Sent::Refused(reason) => {
                self.stop(&reason).await?;
                bail!("the shop refused: {reason}")
            }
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
            body: String::from_utf8_lossy(&body).into_owned(),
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
