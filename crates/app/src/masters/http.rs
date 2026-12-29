//! A client that asks the public sources politely: one request at a time, with a contact in the
//! User-Agent, a rest after each query, and `Retry-After` honoured.

use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, bail, ensure};
use bytes::Bytes;
use reqwest::header::{ACCEPT, ETAG, IF_RANGE, LAST_MODIFIED, RANGE, RETRY_AFTER};
use reqwest::{Client, Response, StatusCode};
use serde_json::Value;

const USER_AGENT: &str = concat!(
    "rainbowshoes/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/blue-jam/rainbowshoes-v2)"
);
/// With a pause of one second, a source may be away for about four minutes.
const ATTEMPTS: u32 = 8;
const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);
/// A query that takes this long is heavy: Wikimedia's robot policy asks for a longer rest.
const HEAVY: Duration = Duration::from_secs(1);
const HEAVY_REST: u32 = 5;

pub struct PoliteClient {
    queries: Client,
    /// No limit on the whole request: a dump takes many minutes.
    downloads: Client,
    pause: Duration,
}

impl PoliteClient {
    pub fn new(pause: Duration) -> anyhow::Result<Self> {
        // Ring is what sqlx already uses. rustls marks it deprecated for lacking post-quantum
        // key exchange, which reading public data doesn't need. Installing fails only when a
        // provider is already installed, which is as good.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let builder = || {
            Client::builder()
                .user_agent(USER_AGENT)
                .connect_timeout(Duration::from_secs(30))
        };
        Ok(Self {
            queries: builder()
                .timeout(Duration::from_secs(120))
                .build()
                .context("building the HTTP client")?,
            downloads: builder()
                .read_timeout(Duration::from_secs(120))
                .build()
                .context("building the HTTP client")?,
            pause,
        })
    }

    /// Posts a form and reads JSON, retrying while the server asks to wait.
    pub async fn post_form(&self, url: &str, form: &[(&str, &str)]) -> anyhow::Result<Value> {
        for attempt in 1..=ATTEMPTS {
            let started = Instant::now();
            let response = self
                .queries
                .post(url)
                .header(ACCEPT, "application/sparql-results+json, application/json")
                .form(form)
                .send()
                .await;
            let asked = match response {
                Ok(response) => {
                    let status = response.status();
                    if is_temporary(status) {
                        tracing::warn!(%status, attempt, "The server asked to try again later");
                        retry_after(&response)
                    } else {
                        ensure!(status.is_success(), "{url} answered {status}");
                        match response.json::<Value>().await {
                            Ok(body) => {
                                let heavy = started.elapsed() >= HEAVY;
                                let rest = if heavy { HEAVY_REST } else { 1 };
                                tokio::time::sleep(self.pause * rest).await;
                                return Ok(body);
                            }
                            Err(error) => {
                                tracing::warn!(%error, attempt, "Reading a response failed");
                                None
                            }
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, attempt, "A request failed");
                    None
                }
            };
            self.wait(attempt, asked).await;
        }
        bail!("{url} failed {ATTEMPTS} times")
    }

    /// When the file at `url` last changed.
    pub async fn last_modified(&self, url: &str) -> anyhow::Result<SystemTime> {
        let response = self
            .queries
            .head(url)
            // The worker's heartbeat waits for this answer.
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .with_context(|| format!("asking about {url}"))?;
        let status = response.status();
        ensure!(status.is_success(), "{url} answered {status}");
        let date = header(&response, LAST_MODIFIED.as_str())
            .with_context(|| format!("{url} says no modification time"))?;
        httpdate::parse_http_date(&date).context("reading the modification time")
    }

    /// Starts reading a large file.
    pub async fn download(&self, url: &str) -> anyhow::Result<Download<'_>> {
        let mut download = Download {
            client: self,
            url: url.to_owned(),
            response: None,
            received: 0,
            total: None,
            version: None,
            attempt: 0,
        };
        download.connect().await?;
        Ok(download)
    }

    async fn wait(&self, attempt: u32, asked: Option<Duration>) {
        if attempt < ATTEMPTS {
            let backoff = self.pause * 2u32.pow(attempt);
            let wait = asked.map_or(backoff, |asked| asked.max(backoff));
            tokio::time::sleep(wait.min(LONGEST_WAIT)).await;
        }
    }
}

fn is_temporary(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

fn header(response: &Response, name: &str) -> Option<String> {
    let value = response.headers().get(name)?.to_str().ok()?;
    Some(value.to_owned())
}

fn retry_after(response: &Response) -> Option<Duration> {
    let seconds = header(response, RETRY_AFTER.as_str())?.parse().ok()?;
    Some(Duration::from_secs(seconds))
}

/// A file being read. A dropped connection continues where it stopped.
pub struct Download<'a> {
    client: &'a PoliteClient,
    url: String,
    response: Option<Response>,
    received: u64,
    total: Option<u64>,
    /// The ETag of the file being read, so a replaced file is never mixed in.
    version: Option<String>,
    /// Failures in a row.
    attempt: u32,
}

impl Download<'_> {
    pub fn received(&self) -> u64 {
        self.received
    }

    /// The next bytes, or `None` once the whole file has arrived.
    pub async fn next_chunk(&mut self) -> anyhow::Result<Option<Bytes>> {
        loop {
            let Some(response) = self.response.as_mut() else {
                self.connect().await?;
                continue;
            };
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    self.received += chunk.len() as u64;
                    self.attempt = 0;
                    return Ok(Some(chunk));
                }
                Ok(None) if self.total.is_none_or(|total| self.received >= total) => {
                    return Ok(None);
                }
                Ok(None) => tracing::warn!(received = self.received, "The download stopped early"),
                Err(error) => {
                    tracing::warn!(%error, received = self.received, "The download broke")
                }
            }
            self.response = None;
        }
    }

    /// Asks for the file from the first byte that is still missing.
    async fn connect(&mut self) -> anyhow::Result<()> {
        loop {
            self.attempt += 1;
            ensure!(
                self.attempt <= ATTEMPTS,
                "{} failed {ATTEMPTS} times in a row",
                self.url
            );
            let mut request = self.client.downloads.get(&self.url);
            if self.received > 0 {
                let version = self
                    .version
                    .as_deref()
                    .context("the download broke and can't be resumed")?;
                request = request
                    .header(RANGE, format!("bytes={}-", self.received))
                    .header(IF_RANGE, version);
            }
            let asked = match request.send().await {
                Ok(response) => {
                    let status = response.status();
                    if is_temporary(status) {
                        tracing::warn!(%status, "The server asked to try again later");
                        retry_after(&response)
                    } else {
                        let expected = match self.received {
                            0 => StatusCode::OK,
                            _ => StatusCode::PARTIAL_CONTENT,
                        };
                        // A full answer to a range request means the file was replaced.
                        ensure!(status == expected, "{} answered {status}", self.url);
                        if self.received == 0 {
                            self.total = response.content_length();
                            self.version = header(&response, ETAG.as_str());
                        }
                        self.response = Some(response);
                        return Ok(());
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "A request failed");
                    None
                }
            };
            self.client.wait(self.attempt, asked).await;
        }
    }
}
