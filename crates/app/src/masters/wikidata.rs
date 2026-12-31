//! Manga, light novel, anime and game works and their characters, from the Wikidata Query Service.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Context;
use serde_json::Value;

use super::http::PoliteClient;

/// Manga and light novels: the originals that adaptations are folded into.
const ORIGINAL_TYPES: &[&str] = &[
    "Q21198342",  // manga series
    "Q8274",      // manga
    "Q865484",    // yonkoma
    "Q213369",    // webcomic
    "Q7978994",   // webtoon
    "Q104213567", // light novel series
    "Q747381",    // light novel
];

const ANIME_AND_GAME_TYPES: &[&str] = &[
    "Q63952888",  // anime television series
    "Q20650540",  // anime film
    "Q220898",    // original video animation
    "Q113671041", // original net animation series
    "Q7889",      // video game
    "Q7058673",   // video game series
];

/// Not works here, but their articles describe the cast of the works in them: media franchises
/// and novel series.
const ARTICLE_ONLY_TYPES: &str = "wd:Q196600 wd:Q1667921";

/// Kinds of items that are characters. "Present in work" also covers places, items and moves.
const CHARACTER_TYPES: &str = "wd:Q80447738 wd:Q15632617 wd:Q87576284 wd:Q3658341 wd:Q1569167 \
    wd:Q95074 wd:Q28020127 wd:Q34315358 wd:Q15773317 wd:Q15711870 wd:Q15773347 wd:Q1114461 \
    wd:Q33093124";

const JA_WIKIPEDIA: &str = "schema:isPartOf <https://ja.wikipedia.org/>";

#[derive(Debug, Default)]
pub struct Work {
    pub name: String,
    pub aliases: BTreeSet<String>,
    /// This work is a VTuber agency whose cast comes from its Japanese Wikipedia article.
    pub agency: bool,
    /// The work's own article on Japanese Wikipedia.
    pub article: Option<String>,
    /// Articles of the franchise or novel series the work belongs to.
    pub source_articles: BTreeSet<String>,
    /// A manga or light novel.
    pub original: bool,
    /// What the work is based on, and the franchises it belongs to.
    pub based_on: BTreeSet<String>,
    pub franchises: BTreeSet<String>,
}

#[derive(Debug, Default)]
pub struct Character {
    pub name: String,
    pub aliases: BTreeSet<String>,
    pub reading: Option<String>,
    pub works: BTreeSet<String>,
}

/// Both maps are keyed by Wikidata ID.
#[derive(Debug, Default)]
pub struct Wikidata {
    pub works: BTreeMap<String, Work>,
    pub characters: BTreeMap<String, Character>,
}

pub async fn fetch(client: &PoliteClient, endpoint: &str) -> anyhow::Result<Wikidata> {
    let mut found = Wikidata::default();
    let originals = ORIGINAL_TYPES.iter().map(|kind| (*kind, true));
    let adaptations = ANIME_AND_GAME_TYPES.iter().map(|kind| (*kind, false));
    for (kind, original) in originals.chain(adaptations) {
        let works = format!("?w wdt:P31 wd:{kind}");
        for row in select(
            client,
            endpoint,
            &format!(
                "SELECT ?w ?l ?article WHERE {{ {works}; rdfs:label ?l FILTER(lang(?l) = \"ja\") \
             OPTIONAL {{ ?p schema:about ?w; {JA_WIKIPEDIA}; schema:name ?article }} }}"
            ),
        )
        .await?
        {
            if let (Some(id), Some(name)) = (row.item("w"), row.text("l")) {
                let work = found.works.entry(id).or_default();
                work.name = name;
                work.article = row.text("article").or(work.article.take());
                work.original |= original;
            }
        }
        for row in select(
            client,
            endpoint,
            &format!(
                "SELECT ?w ?a WHERE {{ {works}; skos:altLabel ?a FILTER(lang(?a) = \"ja\") }}"
            ),
        )
        .await?
        {
            if let (Some(id), Some(alias)) = (row.item("w"), row.text("a"))
                && let Some(work) = found.works.get_mut(&id)
            {
                work.aliases.insert(alias);
            }
        }
        for row in select(
            client,
            endpoint,
            &format!("SELECT ?w ?s WHERE {{ {works}; wdt:P144 ?s }}"),
        )
        .await?
        {
            if let (Some(id), Some(source)) = (row.item("w"), row.item("s"))
                && let Some(work) = found.works.get_mut(&id)
            {
                work.based_on.insert(source);
            }
        }
        for row in select(
            client,
            endpoint,
            &format!("SELECT ?w ?f WHERE {{ {works}; wdt:P8345 ?f }}"),
        )
        .await?
        {
            if let (Some(id), Some(franchise)) = (row.item("w"), row.item("f"))
                && let Some(work) = found.works.get_mut(&id)
            {
                work.franchises.insert(franchise);
            }
        }
        for row in select(
            client,
            endpoint,
            &format!(
                "SELECT ?w ?article WHERE {{ {works}; wdt:P144|wdt:P8345 ?s. ?s wdt:P31 ?st. \
             VALUES ?st {{ {ARTICLE_ONLY_TYPES} }} ?p schema:about ?s; {JA_WIKIPEDIA}; \
             schema:name ?article }}"
            ),
        )
        .await?
        {
            if let (Some(id), Some(article)) = (row.item("w"), row.text("article"))
                && let Some(work) = found.works.get_mut(&id)
            {
                work.source_articles.insert(article);
            }
        }
        let cast =
            format!("{works}. ?c wdt:P1441 ?w; wdt:P31 ?ct. VALUES ?ct {{ {CHARACTER_TYPES} }}");
        for row in select(client, endpoint, &format!(
            "SELECT DISTINCT ?c ?l ?w WHERE {{ {cast} ?c rdfs:label ?l FILTER(lang(?l) = \"ja\") }}"
        ))
        .await?
        {
            if let (Some(id), Some(name), Some(work)) = (row.item("c"), row.text("l"), row.item("w"))
            {
                let character = found.characters.entry(id).or_default();
                character.name = name;
                character.works.insert(work);
            }
        }
        for row in select(client, endpoint, &format!(
            "SELECT DISTINCT ?c ?a WHERE {{ {cast} ?c skos:altLabel ?a FILTER(lang(?a) = \"ja\") }}"
        ))
        .await?
        {
            if let (Some(id), Some(alias)) = (row.item("c"), row.text("a"))
                && let Some(character) = found.characters.get_mut(&id)
            {
                character.aliases.insert(alias);
            }
        }
        for row in select(
            client,
            endpoint,
            &format!("SELECT DISTINCT ?c ?r WHERE {{ {cast} ?c wdt:P1814 ?r }}"),
        )
        .await?
        {
            if let (Some(id), Some(reading)) = (row.item("c"), row.text("r"))
                && let Some(character) = found.characters.get_mut(&id)
            {
                if reading.trim().is_empty() {
                    continue;
                }
                // The smallest of several readings, so that runs agree.
                let smaller = character.reading.as_ref().is_none_or(|old| reading < *old);
                if smaller {
                    character.reading = Some(reading);
                }
            }
        }
    }
    for row in select(
        client,
        endpoint,
        "SELECT ?w ?l ?article WHERE { ?w wdt:P31/wdt:P279* wd:Q126480223; \
         rdfs:label ?l FILTER(lang(?l) = \"ja\") \
         OPTIONAL { ?p schema:about ?w; schema:isPartOf <https://ja.wikipedia.org/>; schema:name ?article } }",
    )
    .await?
    {
        if let (Some(id), Some(name)) = (row.item("w"), row.text("l")) {
            let work = found.works.entry(id).or_default();
            work.name = name;
            work.agency = true;
            work.article = row.text("article").or(work.article.take());
        }
    }
    for row in select(
        client,
        endpoint,
        "SELECT ?w ?a WHERE { ?w wdt:P31/wdt:P279* wd:Q126480223; \
         skos:altLabel ?a FILTER(lang(?a) = \"ja\") }",
    )
    .await?
    {
        if let (Some(id), Some(alias)) = (row.item("w"), row.text("a"))
            && let Some(work) = found.works.get_mut(&id)
        {
            work.aliases.insert(alias);
        }
    }
    Ok(found)
}

struct Row(Value);

impl Row {
    fn text(&self, name: &str) -> Option<String> {
        self.0[name]["value"].as_str().map(str::to_owned)
    }

    /// The `Q…` of an entity, if the value is one.
    fn item(&self, name: &str) -> Option<String> {
        let id = self.0[name]["value"]
            .as_str()?
            .strip_prefix("http://www.wikidata.org/entity/")?;
        let digits = id.strip_prefix('Q')?;
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
    }
}

async fn select(client: &PoliteClient, endpoint: &str, query: &str) -> anyhow::Result<Vec<Row>> {
    let mut body = client.post_form(endpoint, &[("query", query)]).await?;
    let rows = body["results"]["bindings"]
        .as_array_mut()
        .map(std::mem::take)
        .context("the query service answered without results")?;
    Ok(rows.into_iter().map(Row).collect())
}
