//! One run's fetch: Wikidata first, then the articles it points to, then their character lists.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::ensure;

use super::assemble::{Cast, Folding, article_works, assemble};
use super::http::PoliteClient;
use super::wikitext::{self, Page};
use super::{Masters, wikidata, wikipedia};

/// Where the sources are. Tests point these at stand-in servers.
#[derive(Clone, Debug)]
pub struct Sources {
    pub sparql: String,
    pub wiki_api: String,
}

impl Sources {
    /// Wikidata and Japanese Wikipedia.
    pub fn public() -> Self {
        Self {
            sparql: "https://query-next.wikidata.org/sparql".to_owned(),
            wiki_api: "https://ja.wikipedia.org/w/api.php".to_owned(),
        }
    }
}

/// Fails unless every request succeeded. A listed article the wiki has no text for is left out.
pub async fn fetch(client: &PoliteClient, sources: &Sources) -> anyhow::Result<Masters> {
    let data = wikidata::fetch(client, &sources.sparql).await?;
    ensure!(!data.works.is_empty(), "Wikidata listed no works");

    let folding = Folding::new(&data);
    let articles = article_works(&data, &folding);
    tracing::info!(
        works = data.works.len(),
        articles = articles.len(),
        "Reading Wikipedia articles"
    );
    let mut casts = Vec::new();
    let mut lists: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let titles: Vec<String> = articles.keys().cloned().collect();
    let mut unreadable = 0;
    for batch in titles.chunks(wikipedia::BATCH) {
        let pages = wikipedia::fetch(client, &sources.wiki_api, batch).await?;
        for title in batch {
            let Some(text) = pages.get(title) else {
                unreadable += 1;
                continue;
            };
            let article = wikitext::parse(text, Page::Work);
            let works = &articles[title];
            for list in &article.character_pages {
                lists
                    .entry(list.clone())
                    .or_default()
                    .extend(works.iter().cloned());
            }
            casts.push(Cast::new(title, works, article));
        }
    }
    let titles: Vec<String> = lists.keys().cloned().collect();
    tracing::info!(lists = titles.len(), "Reading character lists");
    for batch in titles.chunks(wikipedia::BATCH) {
        let pages = wikipedia::fetch(client, &sources.wiki_api, batch).await?;
        for title in batch {
            match pages.get(title) {
                Some(text) => {
                    let article = wikitext::parse(text, Page::CharacterList);
                    casts.push(Cast::new(title, &lists[title], article));
                }
                None => unreadable += 1,
            }
        }
    }
    tracing::info!(unreadable, "Wikipedia articles read");
    Ok(assemble(data, &folding, casts))
}
