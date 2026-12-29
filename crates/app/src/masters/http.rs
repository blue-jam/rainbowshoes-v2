//! A client that asks the public sources politely: one request at a time, with a contact in the
//! User-Agent, a rest after each query, and `Retry-After` honoured.

use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use bytes::Bytes;
use reqwest::header::{ACCEPT, ETAG, IF_RANGE, LAST_MODIFIED, RANGE, RETRY_AFTER};
use reqwest::{Client, Response, StatusCode};
use serde_json::Value;

pub(crate) const USER_AGENT: &str = concat!(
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
/// A connection that brought this much was worth making: the failures before it are forgotten.
const PROGRESS: u64 = 16 * 1024 * 1024;

pub struct PoliteClient {
    queries: Client,
    /// No limit on the whole request: a dump takes many minutes.
    downloads: Client,
    pause: Duration,
    progress: u64,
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
                // A dump is bzip2 already, and ranges must count the file's own bytes.
                .no_gzip()
                .read_timeout(Duration::from_secs(120))
                .build()
                .context("building the HTTP client")?,
            pause,
            progress: PROGRESS,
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

    /// What tells the file now at `url` from the ones that were there before.
    pub async fn version(&self, url: &str) -> anyhow::Result<String> {
        // The client that downloads, so that both are told the same ETag.
        let response = self
            .downloads
            .head(url)
            // The worker's heartbeat waits for this answer.
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .with_context(|| format!("asking about {url}"))?;
        let status = response.status();
        ensure!(status.is_success(), "{url} answered {status}");
        version_of(&response)
            .with_context(|| format!("{url} says neither an ETag nor a modification time"))
    }

    /// Starts reading a large file.
    pub async fn download(&self, url: &str) -> anyhow::Result<Download<'_>> {
        let mut download = Download {
            client: self,
            url: url.to_owned(),
            response: None,
            received: 0,
            total: None,
            etag: None,
            version: None,
            attempt: 0,
            since_connect: 0,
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

/// Whether a connection that ended, `broke` or not, leaves nothing to ask for. Once everything
/// is here, how it ends doesn't matter; without a length only a clean end says so.
fn at_end(broke: bool, received: u64, total: Option<u64>) -> bool {
    total.map_or(!broke, |total| received >= total)
}

/// The ETag, or else the modification time.
fn version_of(response: &Response) -> Option<String> {
    header(response, ETAG.as_str()).or_else(|| header(response, LAST_MODIFIED.as_str()))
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
    etag: Option<String>,
    version: Option<String>,
    /// Connections made since the last one that made progress.
    attempt: u32,
    /// Bytes the current connection brought.
    since_connect: u64,
}

impl Download<'_> {
    pub fn received(&self) -> u64 {
        self.received
    }

    /// What tells the file being read from other files at the same address.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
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
                    self.since_connect += chunk.len() as u64;
                    if self.since_connect >= self.client.progress {
                        self.attempt = 0;
                        self.since_connect = 0;
                    }
                    return Ok(Some(chunk));
                }
                Ok(None) if at_end(false, self.received, self.total) => return Ok(None),
                Ok(None) => tracing::warn!(received = self.received, "The download stopped early"),
                Err(_) if at_end(true, self.received, self.total) => return Ok(None),
                Err(error) => {
                    tracing::warn!(%error, received = self.received, "The download broke")
                }
            }
            self.response = None;
            self.client.wait(self.attempt, None).await;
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
                    .etag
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
                            self.etag = header(&response, ETAG.as_str());
                            self.version = version_of(&response);
                        }
                        self.since_connect = 0;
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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::body::Body;
    use axum::extract::State;
    use axum::http::{HeaderMap, header};
    use axum::response::IntoResponse;
    use axum::routing::{get, post};
    use futures_util::StreamExt;

    use super::*;

    const FILE: &[u8] = b"0123456789abcdefghij";

    /// How the stand-in answers, and what it was asked.
    #[derive(Default)]
    struct World {
        /// How many bytes each connection sends before it breaks. `None`: all of them.
        sends: Option<usize>,
        /// Answers a range request with the whole file, as when the file was replaced.
        ignores_ranges: bool,
        asked: Vec<(Instant, Option<String>, Option<String>)>,
        /// The first query is refused, asking to wait this many seconds.
        retry_after: Option<u32>,
    }

    type Shared = Arc<Mutex<World>>;

    async fn file(State(world): State<Shared>, headers: HeaderMap) -> axum::response::Response {
        let mut world = world.lock().unwrap();
        let value = |name| {
            headers
                .get(name)
                .map(|v: &axum::http::HeaderValue| v.to_str().unwrap().to_owned())
        };
        let range = value(header::RANGE);
        world
            .asked
            .push((Instant::now(), range.clone(), value(header::IF_RANGE)));
        let from = match &range {
            Some(range) if !world.ignores_ranges => {
                range["bytes=".len()..range.len() - 1].parse().unwrap()
            }
            _ => 0,
        };
        let status = if from > 0 { 206 } else { 200 };
        let rest = &FILE[from..];
        let status = axum::http::StatusCode::from_u16(status).unwrap();
        let etag = (header::ETAG, "\"one\"".to_owned());
        let Some(sends) = world.sends.filter(|sends| *sends < rest.len()) else {
            return (status, [etag], rest).into_response();
        };
        let part: Result<&[u8], std::io::Error> = Ok(&rest[..sends]);
        // The wait lets the part leave before the connection breaks.
        let broken = futures_util::stream::once(async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            Err(std::io::Error::other("dropped"))
        });
        let body = Body::from_stream(futures_util::stream::iter([part]).chain(broken));
        let length = (header::CONTENT_LENGTH, rest.len().to_string());
        (status, [etag, length], body).into_response()
    }

    async fn query(State(world): State<Shared>, body: String) -> axum::response::Response {
        if body.contains("heavy") {
            tokio::time::sleep(HEAVY).await;
        }
        match world.lock().unwrap().retry_after.take() {
            Some(seconds) => {
                let wait = [(header::RETRY_AFTER, seconds.to_string())];
                (axum::http::StatusCode::TOO_MANY_REQUESTS, wait).into_response()
            }
            None => "{}".into_response(),
        }
    }

    async fn serve(world: World) -> (Shared, String) {
        let world = Arc::new(Mutex::new(world));
        let app = Router::new()
            .route("/file", get(file))
            .route("/query", post(query))
            .with_state(world.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (world, base)
    }

    async fn read_all(download: &mut Download<'_>, into: &mut Vec<u8>) -> anyhow::Result<()> {
        while let Some(chunk) = download.next_chunk().await? {
            into.extend_from_slice(&chunk);
        }
        Ok(())
    }

    #[test]
    fn a_break_after_the_last_byte_asks_for_nothing() {
        assert!(at_end(true, 20, Some(20)));
        assert!(at_end(false, 20, Some(20)));
        assert!(!at_end(true, 19, Some(20)));
        assert!(!at_end(false, 19, Some(20)));
        assert!(!at_end(true, 20, None));
        assert!(at_end(false, 20, None));
    }

    #[tokio::test]
    async fn a_broken_download_waits_then_asks_for_the_rest_of_the_same_file() {
        let (world, base) = serve(World {
            sends: Some(12),
            ..World::default()
        })
        .await;
        let client = PoliteClient::new(Duration::from_millis(100)).unwrap();
        let mut download = client.download(&format!("{base}/file")).await.unwrap();
        let mut read = Vec::new();
        read_all(&mut download, &mut read).await.unwrap();
        assert_eq!(read, FILE);
        assert_eq!(download.version(), Some("\"one\""));
        let asked = &world.lock().unwrap().asked;
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[1].1.as_deref(), Some("bytes=12-"));
        assert_eq!(asked[1].2.as_deref(), Some("\"one\""));
        // The server breaks after 50 ms, then the client rests twice its pause.
        assert!(asked[1].0 - asked[0].0 >= Duration::from_millis(250));
    }

    #[tokio::test]
    async fn a_whole_file_in_answer_to_a_range_is_refused() {
        let (_, base) = serve(World {
            sends: Some(12),
            ignores_ranges: true,
            ..World::default()
        })
        .await;
        let client = PoliteClient::new(Duration::from_millis(1)).unwrap();
        let mut download = client.download(&format!("{base}/file")).await.unwrap();
        let mut read = Vec::new();
        let error = read_all(&mut download, &mut read).await.unwrap_err();
        assert!(error.to_string().contains("answered 200"), "{error}");
        assert_eq!(read, &FILE[..12]);
    }

    #[tokio::test]
    async fn connections_that_bring_little_run_out() {
        let (world, base) = serve(World {
            sends: Some(1),
            ..World::default()
        })
        .await;
        let client = PoliteClient::new(Duration::from_millis(1)).unwrap();
        let mut download = client.download(&format!("{base}/file")).await.unwrap();
        assert!(read_all(&mut download, &mut Vec::new()).await.is_err());
        assert_eq!(world.lock().unwrap().asked.len(), ATTEMPTS as usize);
    }

    #[tokio::test]
    async fn connections_that_make_progress_go_on() {
        let (world, base) = serve(World {
            sends: Some(2),
            ..World::default()
        })
        .await;
        let mut client = PoliteClient::new(Duration::from_millis(1)).unwrap();
        client.progress = 2;
        let mut download = client.download(&format!("{base}/file")).await.unwrap();
        let mut read = Vec::new();
        read_all(&mut download, &mut read).await.unwrap();
        assert_eq!(read, FILE);
        assert_eq!(world.lock().unwrap().asked.len(), FILE.len() / 2);
    }

    #[tokio::test]
    async fn a_refusal_is_waited_out_as_long_as_it_asks() {
        let (_, base) = serve(World {
            retry_after: Some(1),
            ..World::default()
        })
        .await;
        let client = PoliteClient::new(Duration::from_millis(1)).unwrap();
        let started = Instant::now();
        client
            .post_form(&format!("{base}/query"), &[("query", "light")])
            .await
            .unwrap();
        assert!(started.elapsed() >= Duration::from_secs(1));
    }

    #[tokio::test]
    async fn a_heavy_query_is_followed_by_a_longer_rest() {
        let (_, base) = serve(World::default()).await;
        let pause = Duration::from_millis(300);
        let client = PoliteClient::new(pause).unwrap();
        let started = Instant::now();
        client
            .post_form(&format!("{base}/query"), &[("query", "heavy")])
            .await
            .unwrap();
        assert!(started.elapsed() >= HEAVY + pause * HEAVY_REST);
    }
}
