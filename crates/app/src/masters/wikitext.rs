//! Reads character and group names out of a Japanese Wikipedia article's wikitext.
//!
//! Articles are written by hand, so this is a set of heuristics, not a parser of the language:
//! a definition term (`; name（reading）`) inside a character section is a character, and a
//! heading above such terms can be a group. Tables are not read.

use quick_xml::escape::resolve_html5_entity;

use super::names::{is_kana, is_reading_of, split_outside_brackets, tidy, without_voice_credit};
use super::{MAX_NAME_CHARS, clean_text, name_key};

/// The longest text taken for a name. Longer terms are sentences.
const MAX_TERM_CHARS: usize = 40;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Character {
    pub name: String,
    pub reading: Option<String>,
    pub family_name: Option<String>,
    pub given_name: Option<String>,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    /// `name_key` of each member.
    pub members: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Article {
    pub characters: Vec<Character>,
    pub groups: Vec<Group>,
    /// Character-list articles this one hands its cast to, from its character sections.
    pub character_pages: Vec<String>,
    /// Character lists linked from anywhere else: the text, other sections, the infobox. They may
    /// be another work's.
    pub mentioned_pages: Vec<String>,
}

/// Which part of an article to read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// A work's own article: only its character sections.
    Work,
    /// A VTuber agency article: current and former talent sections.
    Agency,
    /// A character-list article: everything but the back matter.
    CharacterList,
}

struct Heading {
    level: usize,
    name: String,
}

pub fn parse(wikitext: &str, page: Page) -> Article {
    let text = strip_comments_and_refs(wikitext);
    let mut article = Article::default();
    let mut open: Vec<Heading> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    for (level, title, body) in sections(&text) {
        if level > 0 {
            open.retain(|heading| heading.level < level);
            let mut unused = Vec::new();
            open.push(Heading {
                level,
                name: plain(title, &mut unused),
            });
        }
        let read = is_read(&open, page);
        if page == Page::Work {
            add_pages(&mut article.mentioned_pages, linked(body));
        } else if !read {
            continue;
        }
        let mut links = Vec::new();
        let body = plain(body, &mut links);
        if !read {
            add_pages(&mut article.mentioned_pages, links);
            continue;
        }
        add_pages(&mut article.character_pages, links);
        if skips_terms(&open) {
            continue;
        }
        for line in body.lines() {
            let Some(term) = term_of(line) else { continue };
            for character in characters_in(&term) {
                let member = name_key(&character.name);
                let first_group_level = match page {
                    Page::Work => 3,
                    Page::Agency => 3,
                    Page::CharacterList => 2,
                };
                for heading in open.iter().filter(|h| h.level >= first_group_level) {
                    if let Some(group) = group_name(&heading.name) {
                        add_member(&mut groups, group, member.clone());
                    }
                }
                article.characters.push(character);
            }
        }
    }
    let strong = &article.character_pages;
    article
        .mentioned_pages
        .retain(|title| !strong.contains(title));
    // One member doesn't make a group: such a heading is usually that character's own section.
    groups.retain(|group| group.members.len() >= 2);
    article.groups = groups;
    article
}

/// Adds the titles among `links` that are character lists, once each.
fn add_pages(pages: &mut Vec<String>, links: Vec<String>) {
    for link in links {
        let Some(link) = page_title(&link) else {
            continue;
        };
        if is_article(&link) && is_character_page(&link) && !pages.contains(&link) {
            pages.push(link);
        }
    }
}

/// Whether the title is an article's: a category or a template can hold "の人物" too.
fn is_article(title: &str) -> bool {
    let namespaces = [
        "category:",
        "template:",
        "wikipedia:",
        "portal:",
        "help:",
        "file:",
    ];
    let lower = title.to_lowercase();
    !title.starts_with(':')
        && !["カテゴリ:", "ファイル:"]
            .iter()
            .any(|n| title.starts_with(n))
        && !namespaces.iter().any(|n| lower.starts_with(n))
}

/// What every `[[…]]` in the raw text points to, also inside templates.
fn linked(text: &str) -> Vec<String> {
    text.split("[[")
        .skip(1)
        .filter_map(|after| after.split(['|', ']', '#', '\n']).next())
        .map(str::to_owned)
        .collect()
}

fn add_member(groups: &mut Vec<Group>, name: String, member: String) {
    match groups.iter_mut().find(|group| group.name == name) {
        Some(group) => {
            if !group.members.contains(&member) {
                group.members.push(member);
            }
        }
        None => groups.push(Group {
            name,
            members: vec![member],
        }),
    }
}

/// Splits into (heading level, heading text, body). The lead has level 0.
fn sections(text: &str) -> Vec<(usize, &str, &str)> {
    let mut found = Vec::new();
    let (mut level, mut title, mut start) = (0, "", 0);
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        let marks = trimmed.len() - trimmed.trim_start_matches('=').len();
        // MediaWiki has headings down to level 6.
        if (2..=6).contains(&marks)
            && trimmed.len() > marks * 2
            && trimmed.ends_with(&"=".repeat(marks))
        {
            found.push((level, title, &text[start..offset]));
            level = marks;
            title = trimmed[marks..trimmed.len() - marks].trim();
            start = offset + line.len();
        }
        offset += line.len();
    }
    found.push((level, title, &text[start..]));
    found
}

fn contains_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

fn is_read(open: &[Heading], page: Page) -> bool {
    match page {
        Page::Work => open.iter().any(|heading| {
            heading.level == 2
                && !heading.name.contains("声優")
                && (contains_any(&heading.name, &["登場人物", "登場キャラ", "主な人物"])
                    || heading.name == "キャラクター"
                    || heading.name == "人物")
        }),
        Page::Agency => open.iter().any(|heading| {
            heading.level == 2
                && contains_any(&heading.name, &["所属タレント", "所属メンバー", "メンバー"])
        }),
        Page::CharacterList => !open.iter().any(|heading| {
            contains_any(
                &heading.name,
                &[
                    "脚注",
                    "出典",
                    "注釈",
                    "参考文献",
                    "外部リンク",
                    "関連",
                    "概要",
                ],
            )
        }),
    }
}

/// Sections whose terms are not characters.
fn skips_terms(open: &[Heading]) -> bool {
    open.iter().any(|heading| {
        let name = heading.name.as_str();
        contains_any(
            name,
            &[
                "用語",
                "楽曲",
                "必殺技",
                "武器",
                "アイテム",
                "装備",
                "スタッフ",
            ],
        ) || (name.contains("その他")
            && contains_any(name, &["バンド", "グループ", "ユニット", "組織", "団体"]))
    })
}

/// The title a `{{Main}}` argument points to, also when written as `[[title#section|label]]`,
/// spelled as the dump spells it. Text that can't be a title is dropped.
fn page_title(argument: &str) -> Option<String> {
    let inner = argument.trim().trim_start_matches("[[");
    let written = inner.split(['|', '#', ']']).next().unwrap_or_default();
    // As the wiki reads a link: underscores are spaces, and a first letter is upper case.
    let spaced = written.replace('_', " ");
    let mut title = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let possible = !title.is_empty() && !title.contains(['[', '{', '}', '<', '>']);
    possible.then_some(title)
}

/// Whether an article with this title lists a work's characters.
pub fn is_character_page(title: &str) -> bool {
    // "名前 (架空の人物)" is one character's own article.
    !title.ends_with("(架空の人物)")
        && contains_any(
            title,
            &["登場人物", "登場キャラ", "キャラクター一覧", "の人物"],
        )
}

/// The heading as a group name, unless it is one that only sorts the cast.
fn group_name(heading: &str) -> Option<String> {
    const NOT_GROUPS: &[&str] = &[
        "その他",
        "親族",
        "家族",
        "関係者",
        "関係の",
        "人物",
        "キャラ",
        "登場",
        "主要",
        "メイン",
        "サブ",
        "レギュラー",
        "ゲスト",
        "敵",
        "味方",
        "オリジナル",
        "版",
        "編",
        "章",
        "第",
        "アニメ",
        "漫画",
        "マンガ",
        "ゲーム",
        "小説",
        "映画",
        "劇場",
        "テレビ",
        "ドラマ",
        "期",
        "用語",
        "脇役",
        "の人々",
        "の親",
        "友人",
        "知人",
        "教師",
        "教職員",
        "教員",
        "生徒",
        "先生",
        "作品",
        "シリーズ",
        "一覧",
        "以外",
        "概要",
        "声優",
        "楽曲",
        "不明",
        "未",
        "追加",
        "DLC",
        "コラボ",
        "住人",
        "動物",
        "ペット",
        // The most frequent headings the first real imports took for groups.
        "主人公",
        "ヒロイン",
        "シーズン",
        "年生",
        "一般人",
        "民間人",
        "協力者",
        "クラスメイト",
        "同級生",
        "上級生",
        "下級生",
        "卒業生",
        "常連客",
        "職員",
        "犯罪者",
        "容疑者",
        "構成員",
        "上層部",
        "故人",
        "関係",
    ];
    /// Kinds of being, roles and places. Exact only: "人間椅子" is a band.
    const KINDS: &[&str] = &[
        "人間",
        "人類",
        "人間界",
        "地球",
        "地球人",
        "宇宙人",
        "悪魔",
        "魔族",
        "妖怪",
        "妖精",
        "精霊",
        "天使",
        "神々",
        "女神",
        "神族",
        "竜族",
        "吸血鬼",
        "怪物",
        "怪人",
        "幽霊",
        "ドラゴン",
        "魔物",
        "モンスター",
        "ロボット",
        "王族",
        "皇族",
        "貴族",
        "女性",
        "男性",
        "仲間",
        "仲間たち",
        "選手",
        "学生",
        "市民",
        "軍人",
        "忍者",
        "冒険者",
        "パイロット",
        "戦闘員",
        "無所属",
        "花嫁候補",
        "ボス",
        "中ボス",
        "ボスモンスター",
        "ライバル",
        "ヒーロー",
        "ヴィラン",
        "悪役",
        "NPC",
        "プレイヤー",
        "組織",
        "学校",
        "現代",
        "現世",
        "現実世界",
        "日本",
        "アメリカ",
        "アメリカ合衆国",
        "イギリス",
        "イタリア",
        "ドイツ",
        "フランス",
        "中国",
    ];
    let name = clean_text(&without_parentheses(heading));
    let length = name.chars().count();
    // "ア行", "サ行": the cast sorted by reading.
    let row = length == 2 && name.strip_suffix('行').is_some_and(is_kana);
    let side = name.ends_with('側') || name.ends_with("サイド");
    ((2..=MAX_TERM_CHARS).contains(&length)
        && !contains_any(&name, NOT_GROUPS)
        && !KINDS.contains(&name.as_str())
        && !row
        && !side)
        .then_some(name)
}

/// The term of a `; term : description` line, without a voice credit. As the wiki renders it, the
/// term ends at the first colon.
fn term_of(line: &str) -> Option<String> {
    let rest = line.trim_end().strip_prefix(';')?;
    if rest.starts_with([';', ':']) {
        return None;
    }
    let rest = clean_text(rest);
    // A credit goes first: its colon would leave "名前 声". A colon between brackets is part of
    // what they say about the name.
    let term = split_outside_brackets(without_voice_credit(&rest), &[':']).swap_remove(0);
    Some(term.trim().to_owned())
}

/// Terms that are a role in general, or label a detail of the character above them.
const NOT_NAMES: &[&str] = &[
    "女子生徒",
    "男子生徒",
    "生徒",
    "先生",
    "その他",
    "本名",
    "英名",
    "通称",
    "旧姓",
    "現名",
    "芸名",
    "字",
    "演",
    "覚醒",
    "2次覚醒",
    "必殺技",
    "声",
    "CV",
    "登場作品",
    "コードネーム",
    "ハンドルネーム",
];

struct Part {
    base: String,
    reading: Option<String>,
    aliases: Vec<String>,
}

/// The characters one term names. `愛称 / 名前（よみ）` is one; `A、B` and `A（a） / B（b）` are two.
fn characters_in(term: &str) -> Vec<Character> {
    let mut parts: Vec<Part> = split_outside_brackets(term, &['/', '、'])
        .iter()
        .map(|part| read_part(part))
        .filter(|part| !part.base.is_empty())
        .collect();
    let nickname_first = parts.len() == 2
        && !term.contains('、')
        && parts[0].reading.is_none()
        && parts[1].reading.is_some();
    if nickname_first {
        let nickname = parts.remove(0);
        parts[0].aliases.push(nickname.base);
        parts[0].aliases.extend(nickname.aliases);
    }
    parts.into_iter().filter_map(character_of).collect()
}

fn character_of(part: Part) -> Option<Character> {
    let name = clean_text(&tidy(&part.base)?);
    let length = name.chars().count();
    let generic = [
        "の母",
        "の父",
        "の祖母",
        "の祖父",
        "の両親",
        "の兄",
        "の姉",
        "の弟",
        "の妹",
        "の家族",
        "たち",
        "達",
        "の生徒",
    ];
    if length == 0
        || length > MAX_TERM_CHARS.min(MAX_NAME_CHARS)
        || generic.iter().any(|suffix| name.ends_with(suffix))
        || name.starts_with(['「', '『', '第', '“', '"'])
        || name.ends_with('。')
        || NOT_NAMES.contains(&name.as_str())
        || name.ends_with("声優")
        || name.ends_with("音声")
        || name.ends_with('版')
    {
        return None;
    }
    // Only a two-part reading shows where a Japanese name splits.
    let (mut family_name, mut given_name) = (None, None);
    if let Some(reading) = &part.reading
        && reading.split(' ').count() == 2
        && let Some((family, given)) = name.split_once(' ')
        && !given.contains(' ')
    {
        family_name = Some(family.to_owned());
        given_name = Some(given.to_owned());
    }
    Some(Character {
        aliases: super::clean_aliases(part.aliases, &name),
        name,
        reading: part.reading,
        family_name,
        given_name,
    })
}

/// Separates a name from what its brackets say. Parentheses give a kana reading or a spelling in
/// Latin letters; square and angle brackets hold notes, unless the whole name is inside them.
fn read_part(part: &str) -> Part {
    let mut base = String::new();
    let mut inside = String::new();
    let mut note = String::new();
    // The closing characters still awaited.
    let mut open: Vec<char> = Vec::new();
    let mut kana = Vec::new();
    let mut aliases = Vec::new();
    for (at, c) in part.char_indices() {
        let opens = match c {
            '(' => Some(')'),
            '[' => Some(']'),
            '【' => Some('】'),
            '〔' => Some('〕'),
            '<' => Some('>'),
            _ => None,
        }
        // A lone bracket is text, except a parenthesis: what follows it is about the name.
        .filter(|close| c == '(' || part[at..].contains(*close));
        if let Some(close) = opens {
            open.push(close);
            if open.len() == 1 {
                inside.clear();
                continue;
            }
        } else if open.last() == Some(&c) {
            open.pop();
            if open.is_empty() {
                if c == ')' {
                    let first = inside.split(['、', ',']).next().unwrap_or_default();
                    let first = clean_text(first);
                    if is_kana(&first) {
                        kana.push(first);
                    } else if is_latin_name(&first) {
                        aliases.push(first);
                    }
                } else if note.is_empty() {
                    note.clone_from(&inside);
                }
                continue;
            }
        }
        if open.is_empty() {
            base.push(c);
        } else {
            inside.push(c);
        }
    }
    if base.trim().is_empty() {
        base = note;
    }
    // Chosen here, so that a word about the name never counts as a reading of it.
    let name = tidy(&base)
        .map(|name| clean_text(&name))
        .unwrap_or_default();
    let reading = kana.into_iter().find(|kana| is_reading_of(&name, kana));
    Part {
        base: base.trim().to_owned(),
        reading,
        aliases,
    }
}

fn is_latin_name(text: &str) -> bool {
    text.chars().count() >= 2
        && text.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && text
            .chars()
            .all(|c| c.is_ascii_alphabetic() || " .-'".contains(c) || ('À'..='ž').contains(&c))
}

fn without_parentheses(text: &str) -> String {
    read_part(&clean_text(text)).base
}

fn strip_comments_and_refs(text: &str) -> String {
    let text = remove_between(text, "<!--", "-->");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    // Once no closing tag is left there is no need to look again for each later opening one.
    let mut closers_left = true;
    while let Some(at) = rest.find("<ref") {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let Some(close) = tag_end(tail) else {
            out.push('<');
            rest = &tail[1..];
            continue;
        };
        if tail[..close].ends_with('/') || tail.starts_with("<references") {
            rest = &tail[close + 1..];
            continue;
        }
        let end = closers_left.then(|| tail.find("</ref>")).flatten();
        closers_left = end.is_some();
        rest = match end {
            Some(end) => &tail[end + "</ref>".len()..],
            None => &tail[close + 1..],
        };
    }
    out.push_str(rest);
    out
}

/// Where the tag that starts `text` closes, on the same line.
fn tag_end(text: &str) -> Option<usize> {
    let at = text.find(['>', '\n'])?;
    text[at..].starts_with('>').then_some(at)
}

/// Removes HTML tags. A `<` that starts no tag, as in "身長 < 150cm", is text.
fn without_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let named = tail[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
        match named.then(|| tag_end(tail)).flatten() {
            Some(end) => rest = &tail[end + 1..],
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn remove_between(text: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(open) {
        out.push_str(&rest[..at]);
        match rest[at..].find(close) {
            Some(end) => rest = &rest[at + end + close.len()..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Wikitext as the text a reader sees. Templates that point to another article go to `links`.
fn plain(text: &str, links: &mut Vec<String>) -> String {
    let text = expand(text, "{{", "}}", &mut |inner| template(inner, links));
    let text = expand(&text, "[[", "]]", &mut link);
    // A line break inside a term must not cut it off from its `;`.
    let out = without_tags(&without_external_links(&with_spaces_for_breaks(&text)));
    decode_references(&out.replace("'''", "").replace("''", ""))
}

fn with_spaces_for_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let is_break = tail
            .get(1..3)
            .is_some_and(|name| name.eq_ignore_ascii_case("br"))
            && tail[3..].starts_with(['>', '/', ' ']);
        match is_break.then(|| tag_end(tail)).flatten() {
            Some(end) => {
                out.push(' ');
                rest = &tail[end + 1..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `[https://… label]` as its label.
fn without_external_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let address = &tail[1..];
        let is_link = ["http://", "https://", "//"]
            .iter()
            .any(|scheme| address.starts_with(scheme));
        let end = is_link
            .then(|| tail.find([']', '\n']))
            .flatten()
            .filter(|end| tail[*end..].starts_with(']'));
        match end {
            Some(end) => {
                if let Some((_, label)) = tail[1..end].split_once(' ') {
                    out.push_str(label);
                }
                rest = &tail[end + 1..];
            }
            None => {
                out.push('[');
                rest = address;
            }
        }
    }
    out.push_str(rest);
    out
}

/// HTML character references such as `&amp;` and `&#9734;`. Unknown ones stay as written.
fn decode_references(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        // The longest HTML5 name has 31 letters.
        let name = tail[1..]
            .bytes()
            .take(33)
            .position(|b| !(b.is_ascii_alphanumeric() || b == b'#'))
            .filter(|end| tail[1 + end..].starts_with(';'))
            .map(|end| &tail[1..=end]);
        let decoded = name.and_then(|name| {
            if let Some(number) = name.strip_prefix('#') {
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => number.parse().ok(),
                };
                code.and_then(char::from_u32).map(String::from)
            } else {
                resolve_html5_entity(name).map(str::to_owned)
            }
        });
        match (decoded, name) {
            (Some(decoded), Some(name)) => {
                out.push_str(&decoded);
                rest = &tail[name.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Replaces each balanced `open … close` with what `render` makes of its (already expanded)
/// inside. An unbalanced opener stays as text.
fn expand(text: &str, open: &str, close: &str, render: &mut dyn FnMut(&str) -> String) -> String {
    let mut levels: Vec<String> = vec![String::new()];
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(open) {
            levels.push(String::new());
            rest = after;
        } else if levels.len() > 1
            && let Some(after) = rest.strip_prefix(close)
        {
            let inner = levels.pop().unwrap_or_default();
            let rendered = render(&inner);
            if let Some(level) = levels.last_mut() {
                level.push_str(&rendered);
            }
            rest = after;
        } else {
            let mut chars = rest.chars();
            if let (Some(c), Some(level)) = (chars.next(), levels.last_mut()) {
                level.push(c);
            }
            rest = chars.as_str();
        }
    }
    let mut levels = levels.into_iter();
    let mut out = levels.next().unwrap_or_default();
    for unclosed in levels {
        out.push_str(open);
        out.push_str(&unclosed);
    }
    out
}

/// A template's arguments, split at the `|`s that are not inside a link.
fn arguments(inner: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut depth) = (0, 0usize);
    let bytes = inner.as_bytes();
    for (at, byte) in bytes.iter().enumerate() {
        match byte {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'|' if depth == 0 => {
                parts.push(&inner[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    parts
}

fn template(inner: &str, links: &mut Vec<String>) -> String {
    let parts = arguments(inner);
    let name = parts[0].trim().to_lowercase();
    // Positional arguments; `key=value` ones are formatting.
    let values: Vec<&str> = parts[1..]
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.contains('=') || part.contains("[["))
        .collect();
    let value = |at: usize| values.get(at).copied().unwrap_or_default().to_owned();
    if name.starts_with("読み仮名") || name == "ruby" || name == "ふりがな" {
        let reading = value(1);
        return if reading.is_empty() {
            value(0)
        } else {
            format!("{}（{reading}）", value(0))
        };
    }
    match name.as_str() {
        "vanc" | "visible anchor" | "va" | "nowrap" | "nobr" | "読み" => value(0),
        "lang" => value(1),
        name if name.starts_with("lang-") => value(0),
        "main" | "main2" | "main list" | "see" | "see also" | "seealso" | "詳細" => {
            links.extend(values.iter().map(|title| (*title).to_owned()));
            String::new()
        }
        // `{{See2}}` takes a sentence with links in it.
        "see2" => {
            links.extend(values.iter().flat_map(|sentence| linked(sentence)));
            String::new()
        }
        // The first argument of `{{For2|description|page}}` describes the pages.
        "for2" => {
            for page in values.iter().skip(1) {
                // A title, or a sentence with links in it.
                match linked(page) {
                    found if found.is_empty() => links.push((*page).to_owned()),
                    found => links.extend(found),
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

fn link(inner: &str) -> String {
    let parts: Vec<&str> = inner.split('|').collect();
    let target = parts[0].trim();
    let lower = target.to_lowercase();
    let media = ["file:", "ファイル:", "image:", "画像:", "category:"];
    if media.iter().any(|prefix| lower.starts_with(prefix)) {
        return String::new();
    }
    parts.last().copied().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(article: &Article) -> Vec<&str> {
        article.characters.iter().map(|c| c.name.as_str()).collect()
    }

    /// An invented article in the shapes real ones use.
    const WORK: &str = "\
{{Infobox
| name = 星空バンド
}}
== 概要 ==
; 用語ではない見出し語
== 登場人物・バンド ==
=== {{Anchors|こもれび}}こもれび団 ===
; {{Anchors|青空ひかり}}{{読み仮名_ruby不使用|青空 ひかり|あおぞら ひかり}}
:; アニメ版
:: 説明。
; [[月野しずく|月野 しずく]]（つきの しずく、声 - [[誰か]]）<ref>注記{{Cite web|title=x}}</ref>
=== {{読み仮名_ruby不使用|NIGHT OWLS|ナイト オウルズ}} ===
; ベル / 鈴木鈴（すずき すず）
; {{Vanc|レイン}} (Rain){{efn2|長い
; 注記の中の行
}}
=== その他の登場人物 ===
; 山田太郎（やまだ たろう） / 山田花子（やまだ はなこ）
; ひかりの母
; 「合言葉」
<!-- ; 消した人 -->
== 用語 ==
; 星空
";

    #[test]
    fn reads_the_character_section_only() {
        let article = parse(WORK, Page::Work);
        assert_eq!(
            names(&article),
            [
                "青空 ひかり",
                "月野 しずく",
                "鈴木鈴",
                "レイン",
                "山田太郎",
                "山田花子"
            ]
        );
    }

    #[test]
    fn a_term_ends_at_its_colon_and_labels_are_not_names() {
        let text = "\
== 登場人物 ==
; 星野 光:明るい主人公。
; 月野 雫：転校生
; 風間 翼（かざま つばさ、声：誰か）
; 本名:山田
; 英語版声優：Someone
; 花田 咲:
";
        let article = parse(text, Page::Work);
        assert_eq!(
            names(&article),
            ["星野 光", "月野 雫", "風間 翼", "花田 咲"]
        );
        assert_eq!(
            article.characters[2].reading.as_deref(),
            Some("かざま つばさ")
        );
    }

    #[test]
    fn credits_notes_and_references_stay_out_of_names() {
        let text = "\
== 登場人物 ==
; 青空<br />声:誰か
; 月野 声 - [[誰か]]:説明
; 風間 CV:誰か
; 花田<br/>(はなだ) 声:誰か
; 雷雲<a:b>
; 山川[注:1]
; [https://example.com/a 海原]
; 星野&#9734;
; R&amp;D博士
; &lt;名無し&gt;
; 先輩細胞(アニメ)
; 声:誰か
";
        let article = parse(text, Page::Work);
        assert_eq!(
            names(&article),
            [
                "青空",
                "月野",
                "風間",
                "花田",
                "雷雲",
                "山川",
                "海原",
                "星野☆",
                "R&D博士",
                "名無し",
                "先輩細胞"
            ]
        );
        assert_eq!(article.characters[3].reading.as_deref(), Some("はなだ"));
        assert_eq!(article.characters[10].reading, None);
    }

    #[test]
    fn a_word_in_parentheses_is_no_reading() {
        let text = "== 登場人物 ==\n; 甲 / 乙 (アニメ)\n; 先輩細胞 (アニメ) (せんぱいさいぼう)\n";
        let article = parse(text, Page::Work);
        assert_eq!(names(&article), ["甲", "乙", "先輩細胞"]);
        assert_eq!(
            article.characters[2].reading.as_deref(),
            Some("せんぱいさいぼう")
        );
    }

    #[test]
    fn headings_that_only_sort_the_cast_are_no_groups() {
        for heading in [
            "主人公とその仲間たち",
            "ヒロイン",
            "人間",
            "1年生",
            "シーズン2",
            "サ行",
            "敵側",
            "警察関係",
        ] {
            assert_eq!(group_name(heading), None, "{heading}");
        }
        assert_eq!(group_name("人間椅子").as_deref(), Some("人間椅子"));
        assert_eq!(group_name("飛行").as_deref(), Some("飛行"));
    }

    #[test]
    fn links_outside_character_sections_are_only_mentions() {
        let text = "{{Infobox|一覧=[[甲の登場人物]]}}\n詳しくは[[乙の登場人物|一覧]]。\n\\
                    == あらすじ ==\n{{See2|[[丙の登場人物]]}}\n\\
                    [[Category:架空の人物]]\n== 登場人物 ==\n{{For2|詳しい説明|丁の登場人物}}\n{{For2|派生|[[庚の登場人物]]と[[辛の登場人物]]}}\n{{See2|ほかは「[[己の登場人物#主要|一覧]]」を}}\n{{Main|戊 (架空の人物)}}\n";
        let article = parse(text, Page::Work);
        assert_eq!(
            article.character_pages,
            [
                "丁の登場人物",
                "庚の登場人物",
                "辛の登場人物",
                "己の登場人物"
            ]
        );
        assert_eq!(
            article.mentioned_pages,
            ["甲の登場人物", "乙の登場人物", "丙の登場人物"]
        );
    }

    #[test]
    fn takes_readings_name_parts_and_aliases() {
        let article = parse(WORK, Page::Work);
        let hikari = &article.characters[0];
        assert_eq!(hikari.reading.as_deref(), Some("あおぞら ひかり"));
        assert_eq!(hikari.family_name.as_deref(), Some("青空"));
        assert_eq!(hikari.given_name.as_deref(), Some("ひかり"));
        assert_eq!(
            article.characters[1].reading.as_deref(),
            Some("つきの しずく")
        );
        assert_eq!(article.characters[2].aliases, ["ベル"]);
        assert_eq!(article.characters[3].aliases, ["Rain"]);
    }

    #[test]
    fn a_heading_over_two_characters_is_a_group_unless_it_only_sorts_them() {
        let article = parse(WORK, Page::Work);
        let groups: Vec<&str> = article.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(groups, ["こもれび団", "NIGHT OWLS"]);
        assert_eq!(article.groups[0].members, ["青空ひかり", "月野しずく"]);
    }

    #[test]
    fn follows_character_list_links_in_the_character_section() {
        let text = "== 登場キャラクター ==\n{{Main|星空バンドの登場人物#主要}}\n{{main|別の話題}}\n\
                    == アニメ ==\n{{Main|他作品の登場人物}}\n";
        assert_eq!(
            parse(text, Page::Work).character_pages,
            ["星空バンドの登場人物"]
        );
    }

    #[test]
    fn a_piped_link_in_a_template_gives_its_title() {
        let text = "== 登場人物 ==\n{{Main|[[星の登場人物#主要|一覧]]}}\n\
                    {{See also|[[月の登場人物]]}}\n";
        assert_eq!(
            parse(text, Page::Work).character_pages,
            ["星の登場人物", "月の登場人物"]
        );
    }

    #[test]
    fn a_character_list_is_read_except_its_back_matter() {
        let text = "== 星の学校 ==\n; 一番星\n=== 天文部 ===\n; 二番星\n; 三番星\n\
                    == 脚注 ==\n; 注\n";
        let article = parse(text, Page::CharacterList);
        assert_eq!(names(&article), ["一番星", "二番星", "三番星"]);
        let groups: Vec<&str> = article.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(groups, ["星の学校", "天文部"]);
    }

    #[test]
    fn a_less_than_sign_in_prose_removes_nothing() {
        let text =
            "== 登場人物 ==\n身長 < 150cm\n; 一番星<br />\n; 二番星\n<span>x</span>\n; 三番星\n";
        assert_eq!(
            names(&parse(text, Page::Work)),
            ["一番星", "二番星", "三番星"]
        );
    }

    #[test]
    fn many_unclosed_references_are_read_quickly() {
        let text = format!("== 登場人物 ==\n{}\n; 一番星\n", "<ref>".repeat(100_000));
        let start = std::time::Instant::now();
        assert_eq!(names(&parse(&text, Page::Work)), ["一番星"]);
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn unbalanced_markup_does_not_swallow_the_article() {
        let text = "== 登場人物 ==\n; {{閉じない\n; 次の人\n";
        assert!(names(&parse(text, Page::Work)).contains(&"次の人"));
    }

    #[test]
    fn agency_reads_current_and_former_talents_but_not_staff() {
        let text = "\
== 所属タレント ==
=== 一期生 ===
; {{読み仮名|涼月すい|すずつきすい}}
== 過去の所属タレント ==
; 旧所属の人
== 運営スタッフ ==
; 運営の人
";
        assert_eq!(
            names(&parse(text, Page::Agency)),
            ["涼月すい", "旧所属の人"]
        );
    }
}
