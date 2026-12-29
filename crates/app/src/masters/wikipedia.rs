//! Articles from Japanese Wikipedia through the MediaWiki API: only the titles asked for.

use std::collections::HashMap;

use anyhow::{bail, ensure};
use serde_json::Value;

use super::http::PoliteClient;

/// The most titles the API takes in one request.
pub const BATCH: usize = 50;

/// The wikitext of each requested title the wiki has a text for, redirects followed. A page that
/// was deleted or hidden, or a title of another wiki, is left out: it won't appear by asking again.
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
    let mut continuation: Vec<(String, String)> = Vec::new();
    for _ in 0..=BATCH * 2 {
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
        // A title on another wiki is answered under "interwiki", without pages.
        let pages = query["pages"].as_array();
        ensure!(
            pages.is_some() || query["interwiki"].is_array(),
            "the wiki answered without pages"
        );
        for page in pages.into_iter().flatten() {
            let Some(title) = page["title"].as_str() else {
                continue;
            };
            if let Some(text) = page["revisions"][0]["slots"]["main"]["content"].as_str() {
                contents.insert(title.to_owned(), text.to_owned());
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
            None => return Ok(rename(titles, &renames, &contents)),
        }
    }
    bail!("the wiki kept asking to continue")
}

/// The texts under the titles that were asked for.
fn rename(
    titles: &[String],
    renames: &HashMap<String, String>,
    contents: &HashMap<String, String>,
) -> HashMap<String, String> {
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
    found
}
