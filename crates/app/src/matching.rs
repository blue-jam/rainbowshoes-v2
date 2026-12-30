//! Finds registered names in a product's texts (plans/m3-candidates.md). None of this is verified;
//! the verified job in `candidates.rs` reaches it only through `load_material`.

use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;

use aho_corasick::{AhoCorasick, MatchKind};
use anyhow::Context;
use rainbowshoes_domain::candidate::{Field, Hit, Span, TermKind};
use sudachi::analysis::stateless_tokenizer::StatelessTokenizer;
use sudachi::analysis::{Mode, Tokenize};
use sudachi::config::Config;
use sudachi::dic::dictionary::JapaneseDictionary;
use sudachi::dic::storage::{Storage, SudachiDicData};

use crate::masters::clean_text;

/// The most characters given to Sudachi at once. It takes 49,149 bytes, and a character is four
/// at most.
const MOST_CHARS: usize = 12_000;

/// Splits text into words.
pub struct Words {
    dictionary: JapaneseDictionary,
}

impl Words {
    /// Reads the system dictionary, `system_core.dic` in the V0 format. Everything else Sudachi
    /// needs comes with the crate.
    pub fn open(dictionary: &Path) -> anyhow::Result<Self> {
        let bytes = std::fs::read(dictionary)
            .with_context(|| format!("reading {} failed", dictionary.display()))?;
        let mut config = Config::new_embedded().context("reading Sudachi's settings failed")?;
        // Sudachi's other plugins hide where a short name ends. They join a word with the reading
        // in brackets after it (凛(りん)), read a row of dashes as a long vowel (ミク---), and join
        // short units: an unknown word in katakana with its neighbours (リンポスター), and digits
        // with the kanji for numbers (①一花).
        config.input_text_plugins.retain(|plugin| {
            let class = plugin["class"].as_str();
            class.is_some_and(|class| class.ends_with(".DefaultInputTextPlugin"))
        });
        config.path_rewrite_plugins.clear();
        let dictionary = JapaneseDictionary::from_cfg_storage_with_embedded_chardef(
            &config,
            SudachiDicData::new(Storage::Owned(bytes)),
        )
        .context("loading the Sudachi dictionary failed")?;
        Ok(Self { dictionary })
    }

    /// Where Sudachi's short units start and end in the line, counted in characters.
    fn boundaries(&self, line: &[char]) -> anyhow::Result<HashSet<usize>> {
        let tokenizer = StatelessTokenizer::new(&self.dictionary);
        let mut boundaries = HashSet::new();
        let mut start = 0;
        while start < line.len() {
            let mut end = line.len().min(start + MOST_CHARS);
            // A longer line is cut at white space, which is a boundary anyway, if it has any.
            if end < line.len()
                && let Some(space) = line[start..end].iter().rposition(|c| *c == ' ')
                && space > 0
            {
                end = start + space;
            }
            let part: String = line[start..end].iter().collect();
            let words = tokenizer
                .tokenize(&part, Mode::A, false)
                .context("splitting a line into words failed")?;
            boundaries.extend([start, end]);
            for word in words.iter() {
                boundaries.extend([start + word.begin_c(), start + word.end_c()]);
            }
            start = end;
        }
        // Each digit is a short unit, but a number is one word.
        let is_digit = |at: usize| line.get(at).is_some_and(char::is_ascii_digit);
        boundaries.retain(|at| !(*at > 0 && is_digit(at - 1) && is_digit(*at)));
        Ok(boundaries)
    }
}

/// A registered name to look for.
pub struct Name {
    /// As registered.
    pub term: String,
    pub kind: TermKind,
    /// The ID of the character or the group.
    pub subject: String,
}

/// What a name and a line have in common when they match: NFKC, lower case and no white space.
fn normalize(name: &str) -> String {
    clean_text(name)
        .chars()
        .filter(|c| *c != ' ')
        .flat_map(char::to_lowercase)
        .collect()
}

/// How long a name is, as the rules count it.
pub fn length(name: &str) -> usize {
    normalize(name).chars().count()
}

/// Finds many names at once, overlapping ones included.
struct Finder {
    automaton: AhoCorasick,
}

impl Finder {
    /// The patterns are normalized, and none is empty.
    fn new(patterns: &[String]) -> anyhow::Result<Self> {
        let automaton = AhoCorasick::builder()
            .match_kind(MatchKind::Standard)
            .build(patterns)
            .context("preparing the search for names failed")?;
        Ok(Self { automaton })
    }

    /// Every place a pattern occurs: its number, and its start and end in characters.
    fn find(&self, line: &Line) -> Vec<(usize, Range<usize>)> {
        // Looked up by the byte a character starts at. The end of the text is one too.
        let starts: Vec<usize> = line
            .text
            .char_indices()
            .map(|(at, _)| at)
            .chain([line.text.len()])
            .collect();
        let position = |byte| starts.partition_point(|start| *start < byte);
        self.automaton
            .find_overlapping_iter(&line.text)
            .map(|found| {
                let place = position(found.start())..position(found.end());
                (found.pattern().as_usize(), place)
            })
            .collect()
    }
}

/// Registered names, ready to be looked for.
pub struct Names {
    finder: Finder,
    /// The names of each pattern, `patterns` saying which: many characters share a name.
    names: Vec<Name>,
    patterns: Vec<Range<usize>>,
}

impl Names {
    pub fn new(names: Vec<Name>) -> anyhow::Result<Self> {
        let mut keyed: Vec<(String, Name)> = names
            .into_iter()
            .map(|name| (normalize(&name.term), name))
            .filter(|(key, _)| !key.is_empty())
            .collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let mut keys: Vec<String> = Vec::new();
        let mut names = Vec::with_capacity(keyed.len());
        let mut patterns: Vec<Range<usize>> = Vec::new();
        for (key, name) in keyed {
            if keys.last() != Some(&key) {
                keys.push(key);
                patterns.push(names.len()..names.len());
            }
            names.push(name);
            if let Some(last) = patterns.last_mut() {
                last.end = names.len();
            }
        }
        Ok(Self {
            finder: Finder::new(&keys)?,
            names,
            patterns,
        })
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// One line of one text, normalized as names are.
struct Line {
    field: Field,
    number: usize,
    /// The line before its white space was removed.
    cleaned: Vec<char>,
    text: String,
    /// Which character of `cleaned` each character of `text` came from. Lower case can make two
    /// characters of one.
    origins: Vec<usize>,
}

impl Line {
    fn new(field: Field, number: usize, line: &str) -> Self {
        let cleaned: Vec<char> = clean_text(line).chars().collect();
        let mut text = String::new();
        let mut origins = Vec::new();
        for (origin, c) in cleaned.iter().enumerate().filter(|(_, c)| **c != ' ') {
            for lower in c.to_lowercase() {
                text.push(lower);
                origins.push(origin);
            }
        }
        Self {
            field,
            number,
            cleaned,
            text,
            origins,
        }
    }

    /// The place in `cleaned`, unless an end is inside what was one character.
    fn before_spaces_went(&self, place: &Range<usize>) -> Option<Range<usize>> {
        let first = self.origins[place.start];
        let last = self.origins[place.end - 1];
        let cut = (place.start > 0 && self.origins[place.start - 1] == first)
            || self.origins.get(place.end) == Some(&last);
        (!cut).then_some(first..last + 1)
    }

    fn span(&self, place: &Range<usize>) -> Span {
        Span {
            field: self.field,
            line: self.number,
            start: place.start,
            end: place.end,
        }
    }
}

fn lines<'a>(name: &'a str, detail: Option<&'a str>) -> impl Iterator<Item = Line> + 'a {
    let texts = [
        (Field::ProductName, name),
        (Field::Detail, detail.unwrap_or("")),
    ];
    texts.into_iter().flat_map(|(field, text)| {
        text.split(is_line_end)
            .enumerate()
            .map(move |(number, line)| Line::new(field, number, line))
    })
}

fn is_line_end(c: char) -> bool {
    matches!(
        c,
        '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

fn is_latin_or_digit(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || (matches!(c, '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}') && c.is_alphabetic())
}

/// The double hyphen (U+30A0) and the middle dot (U+30FB) are punctuation.
fn is_kana_or_kanji(c: char) -> bool {
    matches!(c, '\u{3005}'..='\u{3007}' | '\u{3041}'..='\u{309f}' | '\u{30a1}'..='\u{30fa}'
        | '\u{30fc}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}'
        | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3ffff}')
}

fn is_latin(term: &str) -> bool {
    let cleaned = clean_text(term);
    cleaned.chars().any(is_latin_or_digit) && !cleaned.chars().any(is_kana_or_kanji)
}

/// Every occurrence of the names in the product's name and text.
pub fn find_names(
    names: &Names,
    words: &Words,
    product_name: &str,
    detail: Option<&str>,
) -> anyhow::Result<Vec<Hit>> {
    let mut hits = Vec::new();
    for line in lines(product_name, detail) {
        let found = names.finder.find(&line);
        if found.is_empty() {
            continue;
        }
        let boundaries = words.boundaries(&line.cleaned)?;
        for (pattern, place) in found {
            let group = &names.names[names.patterns[pattern].clone()];
            let at = line.before_spaces_went(&place);
            // The neighbours just outside, on the line that still has its white space.
            let before = at
                .as_ref()
                .and_then(|at| at.start.checked_sub(1))
                .map(|index| line.cleaned[index]);
            let after = at.as_ref().and_then(|at| line.cleaned.get(at.end)).copied();
            let is_word = |latin: bool| match &at {
                None => false,
                Some(_) if latin => ![before, after].into_iter().flatten().any(is_latin_or_digit),
                Some(at) => {
                    let ends = |neighbour: Option<char>, position: usize| {
                        neighbour.is_none_or(|c| c == ' ') || boundaries.contains(&position)
                    };
                    ends(before, at.start) && ends(after, at.end)
                }
            };
            for name in group {
                let latin = is_latin(&name.term);
                hits.push(Hit {
                    term: name.term.clone(),
                    span: line.span(&place),
                    kind: name.kind,
                    subject: name.subject.clone(),
                    on_boundary: is_word(latin),
                    latin,
                });
            }
        }
    }
    Ok(hits)
}

/// Every place one of the works' names occurs in the product's name and text.
pub fn find_work_names(
    work_names: &[String],
    product_name: &str,
    detail: Option<&str>,
) -> anyhow::Result<Vec<Span>> {
    let patterns: Vec<String> = work_names
        .iter()
        .map(|name| normalize(name))
        .filter(|name| !name.is_empty())
        .collect();
    let finder = Finder::new(&patterns)?;
    let mut spans = Vec::new();
    for line in lines(product_name, detail) {
        spans.extend(finder.find(&line).iter().map(|(_, place)| line.span(place)));
    }
    Ok(spans)
}
