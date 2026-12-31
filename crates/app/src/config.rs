//! Settings come from environment variables and are checked at startup.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;

use crate::admin::AdminBasicAuth;

/// Minimum Unicode scalar value count for `ADMIN_BASIC_PASSWORD`.
pub const MIN_ADMIN_BASIC_PASSWORD_CHARS: usize = 20;

pub struct ApiConfig {
    pub database_url: String,
    pub bind: SocketAddr,
    pub admin_basic: AdminBasicAuth,
}

pub struct WorkerConfig {
    pub database_url: String,
    /// Where to read the Wikipedia dump from instead of dumps.wikimedia.org, to try an import
    /// against a saved copy.
    pub dump_url: Option<String>,
    /// Whether to crawl AMNIBUS. Off unless `CRAWL_AMNIBUS` is `on`, so that a development
    /// worker doesn't ask a real shop.
    pub crawl_amnibus: bool,
    /// Sudachi's `system_core.dic` in the V0 format. Without it no candidates are made.
    pub sudachi_dictionary: Option<PathBuf>,
}

impl ApiConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let bind = lookup("API_BIND").unwrap_or_else(|| "0.0.0.0:8080".to_owned());
        let admin_user = validate_admin_basic_user(lookup("ADMIN_BASIC_USER"))?;
        let admin_password = validate_admin_basic_password(lookup("ADMIN_BASIC_PASSWORD"))?;
        Ok(Self {
            database_url: required(&lookup, "DATABASE_URL")?,
            bind: bind
                .parse()
                .with_context(|| format!("API_BIND is not an address: {bind}"))?,
            admin_basic: AdminBasicAuth::new(admin_user, admin_password),
        })
    }
}

pub fn validate_admin_basic_user(value: Option<String>) -> anyhow::Result<String> {
    let user = value
        .filter(|v| !v.is_empty())
        .context("ADMIN_BASIC_USER is required")?;
    if user.contains(':') {
        anyhow::bail!("ADMIN_BASIC_USER must not contain ':'");
    }
    Ok(user)
}

pub fn validate_admin_basic_password(value: Option<String>) -> anyhow::Result<String> {
    let password = value
        .filter(|v| !v.is_empty())
        .context("ADMIN_BASIC_PASSWORD is required")?;
    if password.chars().count() < MIN_ADMIN_BASIC_PASSWORD_CHARS {
        anyhow::bail!(
            "ADMIN_BASIC_PASSWORD must be at least {MIN_ADMIN_BASIC_PASSWORD_CHARS} Unicode characters"
        );
    }
    Ok(password)
}

impl WorkerConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        Ok(Self {
            database_url: required(&lookup, "DATABASE_URL")?,
            dump_url: lookup("MASTERS_DUMP_URL").filter(|url| !url.is_empty()),
            crawl_amnibus: match lookup("CRAWL_AMNIBUS").as_deref() {
                None | Some("" | "off") => false,
                Some("on") => true,
                Some(other) => anyhow::bail!("CRAWL_AMNIBUS is on or off, not {other}"),
            },
            sudachi_dictionary: lookup("SUDACHI_DICTIONARY")
                .filter(|path| !path.is_empty())
                .map(PathBuf::from),
        })
    }
}

fn required(lookup: &impl Fn(&str) -> Option<String>, name: &str) -> anyhow::Result<String> {
    lookup(name)
        .filter(|value| !value.is_empty())
        .with_context(|| format!("{name} is required"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_PASSWORD: &str = "0123456789abcdefghij";

    fn lookup<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    fn valid_api_vars() -> [(&'static str, &'static str); 3] {
        [
            ("DATABASE_URL", "postgres://x"),
            ("ADMIN_BASIC_USER", "reviewer"),
            ("ADMIN_BASIC_PASSWORD", VALID_PASSWORD),
        ]
    }

    #[test]
    fn database_url_is_required() {
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("ADMIN_BASIC_USER", "reviewer"),
                ("ADMIN_BASIC_PASSWORD", VALID_PASSWORD),
            ]))
            .is_err()
        );
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", ""),
                ("ADMIN_BASIC_USER", "reviewer"),
                ("ADMIN_BASIC_PASSWORD", VALID_PASSWORD),
            ]))
            .is_err()
        );
    }

    #[test]
    fn admin_basic_user_is_validated() {
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_PASSWORD", VALID_PASSWORD),
            ]))
            .is_err()
        );
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_USER", ""),
                ("ADMIN_BASIC_PASSWORD", VALID_PASSWORD),
            ]))
            .is_err()
        );
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_USER", "admin:extra"),
                ("ADMIN_BASIC_PASSWORD", VALID_PASSWORD),
            ]))
            .is_err()
        );
    }

    #[test]
    fn admin_basic_password_requires_at_least_20_unicode_scalar_values() {
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_USER", "reviewer"),
            ]))
            .is_err()
        );
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_USER", "reviewer"),
                ("ADMIN_BASIC_PASSWORD", ""),
            ]))
            .is_err()
        );
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_USER", "reviewer"),
                ("ADMIN_BASIC_PASSWORD", "1234567890123456789"),
            ]))
            .is_err()
        );
        // 19 emoji = 38 UTF-16 code units / 76 UTF-8 bytes, still < 20 Unicode scalar values.
        let nineteen_emoji = "😀".repeat(19);
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_USER", "reviewer"),
                ("ADMIN_BASIC_PASSWORD", &nineteen_emoji),
            ]))
            .is_err()
        );
        let twenty_emoji = "😀".repeat(20);
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_USER", "reviewer"),
                ("ADMIN_BASIC_PASSWORD", &twenty_emoji),
            ]))
            .is_ok()
        );
        // Password containing ':' is permitted by RFC 7617.
        assert!(
            ApiConfig::from_lookup(lookup(&[
                ("DATABASE_URL", "postgres://x"),
                ("ADMIN_BASIC_USER", "reviewer"),
                ("ADMIN_BASIC_PASSWORD", "pass:with:colons:12345"),
            ]))
            .is_ok()
        );
    }

    #[test]
    fn the_dump_is_elsewhere_only_when_said() {
        let worker = |vars| WorkerConfig::from_lookup(lookup(vars)).unwrap().dump_url;
        assert_eq!(worker(&[("DATABASE_URL", "postgres://x")]), None);
        let elsewhere = [
            ("DATABASE_URL", "postgres://x"),
            ("MASTERS_DUMP_URL", "http://d"),
        ];
        assert_eq!(worker(&elsewhere).as_deref(), Some("http://d"));
    }

    #[test]
    fn candidates_are_made_only_with_a_dictionary() {
        let worker = |path| {
            let vars = [
                ("DATABASE_URL", "postgres://x"),
                ("SUDACHI_DICTIONARY", path),
            ];
            WorkerConfig::from_lookup(lookup(&vars)).map(|config| config.sudachi_dictionary)
        };
        assert_eq!(worker("").unwrap(), None);
        let path = "/d/system_core.dic";
        assert_eq!(worker(path).unwrap(), Some(PathBuf::from(path)));
    }

    #[test]
    fn the_shop_is_crawled_only_when_said() {
        let worker = |value| {
            let vars = [("DATABASE_URL", "postgres://x"), ("CRAWL_AMNIBUS", value)];
            WorkerConfig::from_lookup(lookup(&vars)).map(|config| config.crawl_amnibus)
        };
        assert!(worker("on").unwrap());
        assert!(!worker("off").unwrap());
        assert!(!worker("").unwrap());
        assert!(worker("yes").is_err());
    }

    #[test]
    fn bind_has_a_default_and_is_checked() {
        let config = ApiConfig::from_lookup(lookup(&valid_api_vars())).unwrap();
        assert_eq!(config.bind.port(), 8080);
        let bad = [
            ("DATABASE_URL", "postgres://x"),
            ("ADMIN_BASIC_USER", "reviewer"),
            ("ADMIN_BASIC_PASSWORD", VALID_PASSWORD),
            ("API_BIND", "nowhere"),
        ];
        assert!(ApiConfig::from_lookup(lookup(&bad)).is_err());
    }
}
