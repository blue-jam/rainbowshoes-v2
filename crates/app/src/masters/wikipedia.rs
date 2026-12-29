//! Articles from Japanese Wikipedia through the MediaWiki API: only the titles asked for.

use std::collections::HashMap;

use anyhow::{Context, ensure};
use serde_json::Value;

use super::http::PoliteClient;

/// The most titles the API takes in one request.
pub const BATCH: usize = 50;

/// The wikitext of each requested title that exists, redirects followed. Missing pages are left
/// out.
pub async fn fetch(
    client: &PoliteClient,
    endpoint: &str,
    titles: &[String],
) -> anyhow::Result<HashMap<String, String>> {
    ensure!(titles.len() <= BATCH, "too many titles for one request");
    let joined = titles.join("|");
    let base = [
        ("action", "query"),
        ("prop", "revisions"),
        ("rvprop", "content"),
        ("rvslots", "main"),
        ("redirects", "1"),
        ("format", "json"),
        ("formatversion", "2"),
        ("maxlag", "5"),
        ("titles", joined.as_str()),
    ];
    let mut renames: HashMap<String, String> = HashMap::new();
    let mut contents: HashMap<String, String> = HashMap::new();
    let mut waiting: Vec<String> = Vec::new();
    let mut continuation: Vec<(String, String)> = Vec::new();
    loop {
        let mut form: Vec<(&str, &str)> = base.to_vec();
        form.extend(continuation.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        let body = client.post_form(endpoint, &form).await?;
        let query = &body["query"];
        for list in ["normalized", "redirects"] {
            for entry in query[list].as_array().into_iter().flatten() {
                if let (Some(from), Some(to)) = (entry["from"].as_str(), entry["to"].as_str()) {
                    renames.insert(from.to_owned(), to.to_owned());
                }
            }
        }
        for page in query["pages"]
            .as_array()
            .context("the wiki answered without pages")?
        {
            let Some(title) = page["title"].as_str() else {
                continue;
            };
            match page["revisions"][0]["slots"]["main"]["content"].as_str() {
                Some(text) => {
                    contents.insert(title.to_owned(), text.to_owned());
                }
                None if page.get("missing").is_some() || page.get("invalid").is_some() => {}
                None => waiting.push(title.to_owned()),
            }
        }
        match body["continue"].as_object() {
            Some(next) => {
                continuation = next
                    .iter()
                    .filter_map(|(k, v): (&String, &Value)| {
                        Some((k.clone(), v.as_str()?.to_owned()))
                    })
                    .collect();
            }
            None => break,
        }
    }
    ensure!(
        waiting.iter().all(|title| contents.contains_key(title)),
        "the wiki left pages without their text"
    );
    let mut found = HashMap::new();
    for title in titles {
        let mut target = title;
        // A normalization and then a redirect.
        for _ in 0..2 {
            target = renames.get(target).unwrap_or(target);
        }
        if let Some(text) = contents.get(target) {
            found.insert(title.clone(), text.clone());
        }
    }
    Ok(found)
}
