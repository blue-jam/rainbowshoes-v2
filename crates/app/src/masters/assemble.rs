//! Turns what the sources said into entries, choosing each primary work as plans/m1-masters.md
//! says.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::wikidata::Wikidata;
use super::wikitext::Article;
use super::{Entry, MAX_NAME_CHARS, Masters, clean_aliases, clean_text, name_key};

/// The longest key stored. NFKC can lengthen a name, and a unique index has a size limit.
const MAX_KEY_CHARS: usize = 400;

/// What one article said, and the work it belongs to.
pub struct Cast {
    work: String,
    url: String,
    article: Article,
}

impl Cast {
    /// `works` is not empty: an article is read only because a work points to it.
    pub fn new(title: &str, works: &BTreeSet<String>, article: Article) -> Self {
        Self {
            work: first_id(works.iter()).unwrap_or_default(),
            url: article_url(title),
            article,
        }
    }
}

fn article_url(title: &str) -> String {
    let mut url = String::from("https://ja.wikipedia.org/wiki/");
    for byte in title.replace(' ', "_").bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~!()':,".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// The smallest Wikidata ID, by number.
fn first_id<'a>(ids: impl Iterator<Item = &'a String>) -> Option<String> {
    ids.min_by_key(|id| (id.len(), id.as_str())).cloned()
}

/// Which row each listed work belongs to: an adaptation is folded into its original, so that one
/// title is one work.
pub struct Folding(BTreeMap<String, String>);

impl Folding {
    pub fn new(data: &Wikidata) -> Self {
        // Originals by franchise and title, for adaptations that don't say what they're based on.
        let mut originals: BTreeMap<(&str, String), Vec<&String>> = BTreeMap::new();
        for (id, work) in &data.works {
            if work.original && gets_a_row(&work.name) {
                for franchise in &work.franchises {
                    let key = (franchise.as_str(), name_key(&work.name));
                    originals.entry(key).or_default().push(id);
                }
            }
        }
        let rows = data
            .works
            .iter()
            .filter(|(_, work)| gets_a_row(&work.name))
            .map(|(id, work)| {
                let mut roots = BTreeSet::new();
                find_roots(data, id, &mut BTreeSet::new(), &mut roots);
                roots.remove(id);
                let title = name_key(&work.name);
                let mut row = match roots.len() {
                    1 => roots.first().cloned(),
                    // Several originals: only one with the same title is surely this work.
                    _ => first_id(
                        roots
                            .iter()
                            .filter(|root| name_key(&data.works[*root].name) == title),
                    ),
                };
                if row.is_none() && roots.is_empty() && !work.original {
                    let same_title = work.franchises.iter().flat_map(|franchise| {
                        originals
                            .get(&(franchise.as_str(), title.clone()))
                            .into_iter()
                            .flatten()
                            .copied()
                    });
                    row = first_id(same_title);
                }
                (id.clone(), row.unwrap_or_else(|| id.clone()))
            })
            .collect();
        Self(rows)
    }

    /// The work whose row stands for `id`, if `id` is a listed work.
    pub fn row_of(&self, id: &str) -> Option<&String> {
        self.0.get(id)
    }
}

/// The listed works at the ends of the "based on" chains that start at `id`.
fn find_roots(
    data: &Wikidata,
    id: &String,
    seen: &mut BTreeSet<String>,
    roots: &mut BTreeSet<String>,
) {
    if !seen.insert(id.clone()) {
        return;
    }
    let sources: Vec<&String> = data.works[id]
        .based_on
        .iter()
        .filter(|source| data.works.get(*source).is_some_and(|w| gets_a_row(&w.name)))
        .collect();
    if sources.is_empty() {
        roots.insert(id.clone());
    }
    for source in sources {
        find_roots(data, source, seen, roots);
    }
}

/// The works each article speaks for. A work's own article, or that of one of its adaptations,
/// speaks for that work; the article of a franchise or novel series speaks for the works in it.
pub fn article_works(data: &Wikidata, folding: &Folding) -> BTreeMap<String, BTreeSet<String>> {
    let mut own: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut derived: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (id, work) in &data.works {
        let Some(row) = folding.row_of(id) else {
            continue;
        };
        if let Some(article) = &work.article {
            own.entry(article.clone()).or_default().insert(row.clone());
        }
        for article in &work.source_articles {
            derived
                .entry(article.clone())
                .or_default()
                .insert(row.clone());
        }
    }
    for (article, works) in derived {
        own.entry(article).or_insert(works);
    }
    own
}

fn gets_a_row(name: &str) -> bool {
    (1..=MAX_NAME_CHARS).contains(&clean_text(name).chars().count())
}

/// Wikipedia's entries first, then Wikidata's.
pub fn assemble(data: Wikidata, folding: &Folding, casts: Vec<Cast>) -> Masters {
    // The titles of each work's adaptations become its nicknames.
    let mut nicknames: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (id, work) in &data.works {
        if let Some(row) = folding.row_of(id) {
            let names = nicknames.entry(row).or_default();
            if row != id {
                names.push(work.name.clone());
            }
            names.extend(work.aliases.iter().cloned());
        }
    }
    let works: Vec<Entry> = data
        .works
        .iter()
        .filter(|(id, _)| folding.row_of(id) == Some(*id))
        .map(|(id, work)| {
            let name = clean_text(&work.name);
            Entry {
                id: id.clone(),
                aliases: clean_aliases(nicknames.remove(id.as_str()).unwrap_or_default(), &name),
                source_url: format!("https://www.wikidata.org/wiki/{id}"),
                name,
                ..Entry::default()
            }
        })
        .collect();

    let mut characters = Vec::new();
    let mut groups = Vec::new();
    // The primary works Wikipedia chose, by name.
    let mut on_wikipedia: HashMap<String, BTreeSet<String>> = HashMap::new();
    for cast in casts {
        for character in cast.article.characters {
            let id = name_key(&character.name);
            if id.is_empty() || id.chars().count() > MAX_KEY_CHARS {
                continue;
            }
            on_wikipedia
                .entry(id.clone())
                .or_default()
                .insert(cast.work.clone());
            characters.push(Entry {
                scope: cast.work.clone(),
                id,
                name: character.name,
                source_url: cast.url.clone(),
                family_name: character.family_name,
                given_name: character.given_name,
                reading: character.reading,
                aliases: character.aliases,
                works: vec![cast.work.clone()],
                members: Vec::new(),
            });
        }
        for group in cast.article.groups {
            let id = name_key(&group.name);
            if id.is_empty() || id.chars().count() > MAX_KEY_CHARS {
                continue;
            }
            groups.push(Entry {
                scope: cast.work.clone(),
                id,
                name: group.name,
                source_url: cast.url.clone(),
                members: group.members,
                ..Entry::default()
            });
        }
    }

    for (item, character) in &data.characters {
        let name = clean_text(&character.name);
        let id = name_key(&name);
        // Only works that get a row can be chosen or linked.
        let candidates: BTreeSet<&String> = character
            .works
            .iter()
            .filter_map(|work| folding.row_of(work))
            .collect();
        if id.is_empty() || id.chars().count() > MAX_KEY_CHARS || candidates.is_empty() {
            continue;
        }
        let same_as_wikipedia = on_wikipedia
            .get(&id)
            .and_then(|chosen| first_id(chosen.iter().filter(|work| candidates.contains(work))));
        let with_article = first_id(
            candidates
                .iter()
                .copied()
                .filter(|work| data.works.get(*work).is_some_and(|w| w.article.is_some())),
        );
        let Some(primary) = same_as_wikipedia
            .or(with_article)
            .or_else(|| first_id(candidates.iter().copied()))
        else {
            continue;
        };
        characters.push(Entry {
            scope: primary,
            id,
            source_url: format!("https://www.wikidata.org/wiki/{item}"),
            reading: character
                .reading
                .as_deref()
                .map(clean_text)
                .filter(|reading| !reading.is_empty()),
            aliases: clean_aliases(character.aliases.iter().cloned(), &name),
            works: candidates.into_iter().cloned().collect(),
            name,
            ..Entry::default()
        });
    }

    Masters {
        works,
        characters,
        groups,
    }
}

#[cfg(test)]
mod tests {
    use super::super::wikidata::{Character, Work};
    use super::super::wikitext;
    use super::*;

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn work(name: &str, original: bool, based_on: &[&str]) -> Work {
        Work {
            name: name.to_owned(),
            original,
            based_on: set(based_on),
            ..Work::default()
        }
    }

    fn data(works: Vec<(&str, Work)>) -> Wikidata {
        Wikidata {
            works: works
                .into_iter()
                .map(|(id, w)| (id.to_owned(), w))
                .collect(),
            ..Wikidata::default()
        }
    }

    fn row<'a>(folding: &'a Folding, id: &str) -> &'a str {
        folding.row_of(id).unwrap()
    }

    #[test]
    fn an_adaptation_folds_into_the_original_at_the_end_of_the_chain() {
        let data = data(vec![
            ("Q1", work("星の本", true, &[])),
            ("Q2", work("星の漫画", true, &["Q1"])),
            ("Q3", work("星のアニメ", false, &["Q2"])),
        ]);
        let folding = Folding::new(&data);
        assert_eq!(["Q1", "Q2", "Q3"].map(|id| row(&folding, id)), ["Q1"; 3]);
    }

    #[test]
    fn a_crossover_stays_its_own_work_unless_one_original_has_its_title() {
        let data = data(vec![
            ("Q1", work("甲", true, &[])),
            ("Q2", work("乙", true, &[])),
            ("Q3", work("甲乙大戦", false, &["Q1", "Q2"])),
            ("Q4", work("乙", false, &["Q1", "Q2"])),
        ]);
        let folding = Folding::new(&data);
        assert_eq!(row(&folding, "Q3"), "Q3");
        assert_eq!(row(&folding, "Q4"), "Q2");
    }

    #[test]
    fn a_shared_franchise_and_title_fold_without_a_based_on_statement() {
        let in_franchise = |name, original| Work {
            franchises: set(&["Q100"]),
            ..work(name, original, &[])
        };
        let data = data(vec![
            ("Q1", in_franchise("星", true)),
            ("Q2", in_franchise("星", false)),
            ("Q3", in_franchise("星 第二章", false)),
            ("Q4", work("星", false, &[])),
        ]);
        let folding = Folding::new(&data);
        assert_eq!(
            ["Q2", "Q3", "Q4"].map(|id| row(&folding, id)),
            ["Q1", "Q3", "Q4"]
        );
    }

    #[test]
    fn works_based_on_each_other_do_not_loop() {
        let data = data(vec![
            ("Q1", work("甲", false, &["Q2"])),
            ("Q2", work("乙", false, &["Q1"])),
        ]);
        let folding = Folding::new(&data);
        assert_eq!(row(&folding, "Q1"), "Q1");
        assert_eq!(row(&folding, "Q2"), "Q2");
    }

    fn character(name: &str, works: &[&str]) -> Character {
        Character {
            name: name.to_owned(),
            works: set(works),
            ..Character::default()
        }
    }

    #[test]
    fn wikidata_characters_get_their_primary_work_as_the_plan_says() {
        let with_article = |name| Work {
            article: Some(name_key(name)),
            ..work(name, false, &[])
        };
        let mut data = data(vec![
            ("Q2", work("記事なし", false, &[])),
            ("Q3", work("記事なし二", false, &[])),
            ("Q10", with_article("記事あり")),
            ("Q11", with_article("一覧の作品")),
        ]);
        for (id, c) in [
            ("Q900", character("一覧にいる人", &["Q10", "Q11"])),
            ("Q901", character("記事を選ぶ人", &["Q2", "Q10"])),
            ("Q902", character("最小を選ぶ人", &["Q3", "Q2"])),
            ("Q903", character("作品のない人", &["Q999"])),
        ] {
            data.characters.insert(id.to_owned(), c);
        }
        let folding = Folding::new(&data);
        let listed = wikitext::parse("== 登場人物 ==\n; 一覧にいる人\n", wikitext::Page::Work);
        let casts = vec![Cast::new("一覧の作品", &set(&["Q11"]), listed)];
        let masters = assemble(data, &folding, casts);
        let primary: Vec<(&str, &str)> = masters
            .characters
            .iter()
            .map(|c| (c.name.as_str(), c.scope.as_str()))
            .collect();
        assert_eq!(
            primary,
            [
                ("一覧にいる人", "Q11"),
                ("一覧にいる人", "Q11"),
                ("記事を選ぶ人", "Q10"),
                ("最小を選ぶ人", "Q2"),
            ]
        );
    }

    #[test]
    fn a_folded_work_gives_its_title_and_article_to_the_original() {
        let mut anime = work("星のアニメ", false, &["Q1"]);
        anime.article = Some("星 (アニメ)".to_owned());
        let data = data(vec![("Q1", work("星", true, &[])), ("Q2", anime)]);
        let folding = Folding::new(&data);
        assert_eq!(article_works(&data, &folding)["星 (アニメ)"], set(&["Q1"]));
        let masters = assemble(data, &folding, Vec::new());
        assert_eq!(masters.works.len(), 1);
        assert_eq!(masters.works[0].aliases, ["星のアニメ"]);
    }
}
