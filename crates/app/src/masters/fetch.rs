//! One run's fetch: Wikidata first, then one pass over the Wikipedia dump.

use std::collections::{BTreeMap, HashMap};

use anyhow::ensure;

use super::assemble::{Cast, Folding, ListLinks, Titles, agency_articles, article_works, assemble};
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
    let mut articles = article_works(&data, &folding);
    let agencies = agency_articles(&data, &folding);
    for (article, works) in &agencies {
        articles
            .entry(article.clone())
            .or_default()
            .extend(works.iter().cloned());
    }
    tracing::info!(
        works = data.works.len(),
        articles = articles.len(),
        "Reading the Wikipedia dump"
    );
    let mut found = dump::scan(
        client,
        &sources.dump,
        articles.keys().cloned().collect(),
        agencies.keys().cloned().collect(),
    )
    .await?;

    let titles = Titles::new(&data, &folding);
    // How many listed titles lead to each article, so the last one can take it without a copy.
    let mut uses: HashMap<String, usize> = HashMap::new();
    for title in articles.keys() {
        *uses.entry(found.target(title).to_owned()).or_default() += 1;
    }
    let mut casts = Vec::new();
    let mut lists: BTreeMap<String, ListLinks> = BTreeMap::new();
    let mut unreadable = 0;
    // Redirected articles that were read, and why the others weren't.
    let (mut followed_redirects, mut unread_to_sections, mut unread_to_pages) = (0, 0, 0);
    for (title, works) in &articles {
        let target = found.target(title).to_owned();
        let left = uses.entry(target.clone()).or_default();
        *left -= 1;
        let article = if *left == 0 {
            found.works.remove(&target)
        } else {
            found.works.get(&target).cloned()
        };
        let Some(article) = article else {
            unreadable += 1;
            if let Some(to) = found.redirects.get(title) {
                tracing::debug!(title, to, "A redirected article wasn't read");
                if found.to_sections.contains(title) {
                    unread_to_sections += 1;
                } else {
                    unread_to_pages += 1;
                }
            }
            continue;
        };
        if target != *title {
            followed_redirects += 1;
        }
        for list in &article.character_pages {
            let links = lists.entry(found.target(list).to_owned()).or_default();
            links.strong.extend(works.iter().cloned());
        }
        for list in &article.mentioned_pages {
            let links = lists.entry(found.target(list).to_owned()).or_default();
            links.mentioned.extend(works.iter().cloned());
        }
        casts.push(Cast::new(title, works, article));
    }
    // A link to a list the dump doesn't hold: a page to be written, or one not yet in it.
    let missing_lists = lists
        .keys()
        .filter(|title| !found.lists.contains_key(*title))
        .count();
    // Every list in the dump, linked or not.
    let (mut owned_lists, mut unowned_lists) = (0, 0);
    let unlinked = ListLinks::default();
    for (title, list) in std::mem::take(&mut found.lists) {
        let links = lists.get(&title).unwrap_or(&unlinked);
        let characters = list.characters.len();
        match Cast::of_list(&title, links, &titles, list) {
            Some(cast) => {
                owned_lists += 1;
                casts.push(cast);
            }
            None => {
                tracing::debug!(title, characters, "No work owns this character list");
                unowned_lists += 1;
            }
        }
    }
    tracing::info!(
        unreadable,
        followed_redirects,
        unread_to_sections,
        unread_to_pages,
        owned_lists,
        unowned_lists,
        missing_lists,
        "Wikipedia dump read"
    );
    let dump_version = found.version.take();
    let mut masters = assemble(data, &folding, casts);
    masters.dump_version = dump_version;
    Ok(masters)
}
