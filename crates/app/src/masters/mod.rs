//! Fetching and storing the master data: works, characters and groups. None of this is verified;
//! the verified job in `import.rs` reaches it only through its adapters.

pub mod assemble;
pub mod dump;
pub mod fetch;
pub mod http;
mod names;
pub mod store;
pub mod wikidata;
pub mod wikitext;

use rainbowshoes_domain::master::{MasterKey, Record};
use unicode_normalization::UnicodeNormalization;

/// The longest name a row can hold. Matches IMPORT-4 and the database checks.
pub const MAX_NAME_CHARS: usize = 200;

/// Everything one source says about one work, character or group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// Empty for a work, the primary work's Wikidata ID otherwise.
    pub scope: String,
    /// The Wikidata ID for a work, the normalized name otherwise.
    pub id: String,
    pub name: String,
    pub source_url: String,
    pub family_name: Option<String>,
    pub given_name: Option<String>,
    pub reading: Option<String>,
    pub aliases: Vec<String>,
    /// Characters only: every work the character belongs to, the primary one included.
    pub works: Vec<String>,
    /// Groups only: the normalized names of the members.
    pub members: Vec<String>,
    /// Works only: other works it is related to, such as the original of a spin-off.
    pub related: Vec<String>,
}

impl Entry {
    pub fn record(&self) -> Record {
        Record {
            key: MasterKey {
                scope: self.scope.clone(),
                id: self.id.clone(),
            },
            name: self.name.clone(),
        }
    }
}

/// What one run fetched, the preferred source first within each kind.
#[derive(Debug, Default)]
pub struct Masters {
    pub works: Vec<Entry>,
    pub characters: Vec<Entry>,
    pub groups: Vec<Entry>,
    /// What tells the dump that was read apart from other dumps.
    pub dump_version: Option<String>,
}

/// NFKC, without control characters, with runs of white space as one space and none at the ends.
/// This is the text people see.
pub fn clean_text(text: &str) -> String {
    let normalized: String = text
        .nfkc()
        .filter(|c| !is_invisible(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Characters that show nothing: a soft hyphen, zero-width characters and direction marks.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2064}' | '\u{feff}')
}

/// What makes two names the same one: `clean_text` without any white space, so that
/// "後藤 ひとり" (Wikipedia) and "後藤ひとり" (Wikidata) match.
pub fn name_key(name: &str) -> String {
    clean_text(name).replace(' ', "")
}

/// Cleaned names that fit a row, without repeats and without `name` itself.
pub fn clean_aliases(aliases: impl IntoIterator<Item = String>, name: &str) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for alias in aliases {
        let alias = clean_text(&alias);
        let fits = (1..=MAX_NAME_CHARS).contains(&alias.chars().count());
        if fits && alias != name && !cleaned.contains(&alias) {
            cleaned.push(alias);
        }
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_nfkc_with_single_spaces() {
        assert_eq!(clean_text("  ｱｲﾄﾞﾙ　　Ａ１ \u{0}x "), "アイドル A1 x");
    }

    #[test]
    fn invisible_characters_are_dropped() {
        assert_eq!(clean_text("青\u{200e}空\u{200b}"), "青空");
        assert_eq!(clean_text("\u{200b}"), "");
    }

    #[test]
    fn name_keys_ignore_white_space_and_width() {
        assert_eq!(name_key("後藤　ひとり"), name_key("後藤ひとり"));
        assert_eq!(name_key("ＳＩＣＫ　ＨＡＣＫ"), "SICKHACK");
    }

    #[test]
    fn aliases_drop_repeats_the_name_and_oversized_text() {
        let aliases = ["ぼっち", " ぼっち ", "後藤ひとり", "", &"a".repeat(201)];
        let cleaned = clean_aliases(aliases.map(str::to_owned), "後藤ひとり");
        assert_eq!(cleaned, ["ぼっち"]);
    }
}
