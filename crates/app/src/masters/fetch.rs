//! One run's fetch: Wikidata first, then one pass over the Wikipedia dump.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::ensure;

use super::assemble::{Cast, Folding, article_works, assemble};
use super::http::PoliteClient;
use super::{Masters, dump, wikidata};

/// Where the sources are. Tests point these at stand-in servers.
#[derive(Clone, Debug)]
pub struct Sources {
    pub sparql: String,
    pub dump: String,
}

impl Sources {
    /// Wikidata and Japanese Wikipedia's dump.
    pub fn public() -> Self {
        Self {
            sparql: "https://query-next.wikidata.org/sparql".to_owned(),
            dump: "https://dumps.wikimedia.org/jawiki/latest/jawiki-latest-pages-articles.xml.bz2"
                .to_owned(),
        }
    }
}

/// Fails unless every query succeeded and the dump arrived complete. A listed article the dump
/// doesn't hold is left out.
pub async fn fetch(client: &PoliteClient, sources: &Sources) -> anyhow::Result<Masters> {
    let data = wikidata::fetch(client, &sources.sparql).await?;
    ensure!(!data.works.is_empty(), "Wikidata listed no works");

    let folding = Folding::new(&data);
    let articles = article_works(&data, &folding);
    tracing::info!(
        works = data.works.len(),
        articles = articles.len(),
        "Reading the Wikipedia dump"
    );
    let found = dump::scan(client, &sources.dump, articles.keys().cloned().collect()).await?;

    let mut casts = Vec::new();
    let mut lists: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unreadable = 0;
    for (title, works) in &articles {
        let Some(article) = found.works.get(found.target(title)) else {
            unreadable += 1;
            continue;
        };
        for list in &article.character_pages {
            lists
                .entry(found.target(list).to_owned())
                .or_default()
                .extend(works.iter().cloned());
        }
        casts.push(Cast::new(title, works, article.clone()));
    }
    for (title, works) in &lists {
        match found.lists.get(title) {
            Some(list) => casts.push(Cast::of_list(title, works, &data, list.clone())),
            None => unreadable += 1,
        }
    }
    tracing::info!(lists = lists.len(), unreadable, "Wikipedia dump read");
    Ok(assemble(data, &folding, casts))
}
