//! What a shop's robots.txt asks of us (RFC 9309, and the common `Crawl-delay`).

use std::time::Duration;

/// Our name in a `User-agent` line.
const AGENT: &str = "rainbowshoes";
/// A delay longer than this is read as this.
const LONGEST_DELAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Robots {
    /// (allows, path pattern)
    rules: Vec<(bool, String)>,
    pub delay: Duration,
}

impl Robots {
    /// The group that names us, or else the one for `*`. Groups with the same name add up.
    pub fn parse(text: &str) -> Self {
        let mut named = Self::default();
        let mut anyone = Self::default();
        let mut is_named = false;
        let (mut to_us, mut to_anyone, mut in_agents) = (false, false, false);
        for line in text.trim_start_matches('\u{feff}').split(['\n', '\r']) {
            let line = line.split('#').next().unwrap_or_default();
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            if key == "user-agent" {
                if !in_agents {
                    (to_us, to_anyone, in_agents) = (false, false, true);
                }
                to_us |= value.eq_ignore_ascii_case(AGENT);
                to_anyone |= value == "*";
                is_named |= to_us;
                continue;
            }
            if !matches!(key.as_str(), "allow" | "disallow" | "crawl-delay") {
                continue;
            }
            in_agents = false;
            for (applies, group) in [(to_us, &mut named), (to_anyone, &mut anyone)] {
                if !applies {
                    continue;
                }
                if key == "crawl-delay" {
                    if let Ok(seconds) = value.parse::<f64>()
                        && seconds >= 0.0
                    {
                        let seconds = seconds.min(LONGEST_DELAY.as_secs_f64());
                        group.delay = group.delay.max(Duration::from_secs_f64(seconds));
                    }
                } else if !value.is_empty() {
                    group.rules.push((key == "allow", value.to_owned()));
                }
            }
        }
        if is_named { named } else { anyone }
    }

    /// The longest matching rule decides, and `Allow` wins a tie. No rule allows.
    pub fn allows(&self, path: &str) -> bool {
        self.rules
            .iter()
            .filter(|(_, pattern)| matches(pattern, path))
            .max_by_key(|(allows, pattern)| (pattern.len(), *allows))
            .is_none_or(|(allows, _)| *allows)
    }
}

/// `*` stands for any text, and a final `$` for the end of the path.
fn matches(pattern: &str, path: &str) -> bool {
    let (pattern, to_end) = match pattern.strip_suffix('$') {
        Some(pattern) => (pattern, true),
        None => (pattern, false),
    };
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return !to_end || rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    if to_end {
        rest.ends_with(last)
    } else {
        rest.contains(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shop_asks_only_for_a_delay() {
        let text = "User-agent: Googlebot\nAllow: /\n\nUser-Agent: ccbot\nDisallow: /\n\n\
                    User-agent: *\nCrawl-delay: 15\n";
        let robots = Robots::parse(text);
        assert_eq!(robots.delay, Duration::from_secs(15));
        assert!(robots.allows("/products/list"));
    }

    #[test]
    fn the_longest_rule_decides() {
        let robots = Robots::parse(
            "User-agent: *\nDisallow: /products\nAllow: /products/list\nDisallow: /*?page=$\n",
        );
        assert!(!robots.allows("/products/title/1"));
        assert!(robots.allows("/products/list"));
        assert!(robots.allows("/help"));
    }

    #[test]
    fn a_group_that_names_us_replaces_the_one_for_anyone() {
        let robots = Robots::parse(
            "User-agent: *\nCrawl-delay: 90\n\nUser-agent: other\nUser-agent: RainbowShoes\n\
             Disallow: /products/title/\n",
        );
        assert_eq!(robots.delay, Duration::ZERO);
        assert!(!robots.allows("/products/title/1?page=2"));
        assert!(robots.allows("/products/list"));
    }

    #[test]
    fn wildcards_and_ends_are_read() {
        assert!(matches("/a/*/c", "/a/b/c/d"));
        assert!(!matches("/a/*/c$", "/a/b/c/d"));
        assert!(matches("/*.json$", "/a/b.json"));
        assert!(matches("/a$", "/a"));
        assert!(!matches("/a$", "/ab"));
        assert!(!matches("/a*z", "/abc"));
    }
}
