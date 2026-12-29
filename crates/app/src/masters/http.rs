//! A client that asks the public sources politely: one request at a time, with a contact in the
//! User-Agent, a pause after each request, and `Retry-After` honoured.

use std::time::Duration;

use anyhow::{Context, bail};
use reqwest::header::{ACCEPT, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde_json::Value;

const USER_AGENT: &str = concat!(
    "rainbowshoes/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/blue-jam/rainbowshoes-v2)"
);
/// With a pause of one second, a source may be away for about four minutes.
const ATTEMPTS: u32 = 8;
const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);

pub struct PoliteClient {
    client: Client,
    pause: Duration,
}

impl PoliteClient {
    pub fn new(pause: Duration) -> anyhow::Result<Self> {
        // Ring is what sqlx already uses. rustls marks it deprecated for lacking post-quantum
        // key exchange, which reading public pages doesn't need. Installing fails only when a
        // provider is already installed, which is as good.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(120))
            .build()
            .context("building the HTTP client")?;
        Ok(Self { client, pause })
    }

    /// Posts a form and reads JSON, retrying while the server asks to wait.
    pub async fn post_form(&self, url: &str, form: &[(&str, &str)]) -> anyhow::Result<Value> {
        for attempt in 1..=ATTEMPTS {
            let response = self
                .client
                .post(url)
                .header(ACCEPT, "application/sparql-results+json, application/json")
                .form(form)
                .send()
                .await;
            let wait = match response {
                Ok(response) => {
                    let status = response.status();
                    let retry_after = response
                        .headers()
                        .get(RETRY_AFTER)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.parse().ok())
                        .map(Duration::from_secs);
                    if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                        tracing::warn!(%status, attempt, "The server asked to try again later");
                        retry_after
                    } else if !status.is_success() {
                        bail!("{url} answered {status}");
                    } else {
                        match response.json::<Value>().await {
                            // MediaWiki reports a lagging database in a successful response.
                            Ok(body) if body["error"]["code"] == "maxlag" => {
                                tracing::warn!(attempt, "The wiki is lagging");
                                retry_after
                            }
                            Ok(body) if body.get("error").is_some() => {
                                bail!("{url} answered with an error: {}", body["error"]["code"])
                            }
                            Ok(body) => {
                                tokio::time::sleep(self.pause).await;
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
            if attempt < ATTEMPTS {
                let backoff = self.pause * 2u32.pow(attempt);
                let wait = wait.map_or(backoff, |asked| asked.max(backoff));
                tokio::time::sleep(wait.min(LONGEST_WAIT)).await;
            }
        }
        bail!("{url} failed {ATTEMPTS} times")
    }
}
