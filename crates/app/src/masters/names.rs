//! Cuts a name free of what articles write around it: brackets, voice credits, marks and notes.
//! The text given here is NFKC, so full-width colons, parentheses and Latin letters are ASCII.

/// Opening and closing characters. A colon or a slash between a pair belongs to what the pair says.
const PAIRS: &[(char, char)] = &[
    ('(', ')'),
    ('<', '>'),
    ('[', ']'),
    ('【', '】'),
    ('〔', '〕'),
    ('《', '》'),
    ('〈', '〉'),
    ('≪', '≫'),
];

/// Which characters are inside (or are) a matched pair. A lone "<" or "[" encloses nothing.
fn enclosed(chars: &[char]) -> Vec<bool> {
    let mut inside = vec![false; chars.len()];
    let mut open: Vec<(usize, char)> = Vec::new();
    for (at, c) in chars.iter().enumerate() {
        if let Some((_, close)) = PAIRS.iter().find(|(open, _)| open == c) {
            open.push((at, *close));
        } else if let Some(depth) = open.iter().rposition(|(_, close)| close == c) {
            let (start, _) = open[depth];
            open.truncate(depth);
            inside[start..=at].fill(true);
        }
    }
    inside
}

pub fn split_outside_brackets(text: &str, separators: &[char]) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let inside = enclosed(&chars);
    let mut parts = vec![String::new()];
    for (c, inside) in chars.into_iter().zip(inside) {
        if !inside && separators.contains(&c) {
            parts.push(String::new());
        } else if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    parts
}

/// What stands between a voice-credit word and the actor's name.
const CREDIT_MARKS: &[char] = &[':', ';', '-', '‐', '‑', '–', '—', '―', '−', '='];

/// The term without the voice credit that follows the name, as in "名前 声:誰か" or "名前 CV.誰か".
/// The words stay when no mark follows them, and in names like "天の声".
pub fn without_voice_credit(term: &str) -> &str {
    let chars: Vec<char> = term.chars().collect();
    let inside = enclosed(&chars);
    for (index, (at, _)) in term.char_indices().enumerate() {
        if !inside[index] && starts_voice_credit(&term[..at], &term[at..]) {
            return term[..at]
                .trim_end_matches(|c: char| c.is_whitespace() || "/、,・(<[".contains(c))
                .trim_end_matches(CREDIT_MARKS)
                .trim_end();
        }
    }
    term
}

fn starts_voice_credit(before: &str, rest: &str) -> bool {
    let previous = before.chars().next_back();
    let followed_by = |word: &str| {
        let after = rest.strip_prefix(word)?.trim_start();
        let mark = after.chars().next()?;
        Some((mark, after[mark.len_utf8()..].chars().next()))
    };
    // Longer words only when they stand apart: "英語版声優:" labels a detail of the character
    // above.
    if previous.is_none_or(|c| c.is_whitespace() || c == ')')
        && ["声優", "音声", "日本語音声", "英語音声"]
            .iter()
            .any(|word| followed_by(word).is_some_and(|(mark, _)| CREDIT_MARKS.contains(&mark)))
    {
        return true;
    }
    // "天の声", "歌声" and "音声" are words of their own.
    if before
        .trim_end()
        .chars()
        .next_back()
        .is_none_or(|c| !"の歌音".contains(c))
        && followed_by("声").is_some_and(|(mark, _)| CREDIT_MARKS.contains(&mark))
    {
        return true;
    }
    // "SCV-13" and "CV-22" are names.
    let latin = previous.is_some_and(|c| c.is_ascii_alphabetic());
    !latin
        && ["CV", "cv", "C.V."].iter().any(|word| {
            followed_by(word).is_some_and(|(mark, next)| {
                // "C.V." ends in the mark already: anything after it is the actor.
                let marked = *word == "C.V." || mark == '.' || CREDIT_MARKS.contains(&mark);
                let numbered = next.is_some_and(|c| c.is_ascii_digit());
                marked && !numbered
            })
        })
}

/// Marks that lists put in front of a name.
const LEADING_MARKS: &str = "*☆★◆◇■□●○◎◯▲△▼▽♦♢♪♡♥→←↑↓・‐‑–—―-†‡✝_=+※";

/// Brackets around an epithet or a whole name.
const WRAPS: &[(char, char)] = &[('《', '》'), ('〈', '〉'), ('≪', '≫'), ('〝', '〟')];

/// The name without notes after "※", leading marks and an epithet in front of it. `None` when no
/// letter or digit is left.
pub fn tidy(name: &str) -> Option<String> {
    let mut name = name.trim();
    loop {
        let before = name;
        // A note after the name, or a mark in front of it.
        if let Some((head, _)) = name.split_once('※')
            && !head.trim().is_empty()
        {
            name = head.trim();
        }
        if let Some(mark) = name.chars().next().filter(|c| LEADING_MARKS.contains(*c)) {
            name = name[mark.len_utf8()..].trim_start();
            name = name.strip_suffix(mark).unwrap_or(name).trim_end();
        }
        name = unwrap(name);
        if name == before {
            break;
        }
    }
    name.chars()
        .any(char::is_alphanumeric)
        .then(|| name.to_owned())
}

/// "《名前》" is "名前", and "《二つ名》名前" is "名前". "《二つ名》のマルタ" stays as written.
fn unwrap(name: &str) -> &str {
    let Some(first) = name.chars().next() else {
        return name;
    };
    let Some((_, close)) = WRAPS.iter().find(|(open, _)| *open == first) else {
        return name;
    };
    let inner = &name[first.len_utf8()..];
    let Some((inside, rest)) = inner.split_once(*close) else {
        return name;
    };
    let rest = rest.trim();
    if rest.is_empty() {
        inside.trim()
    } else if rest.chars().count() >= 2 && !rest.starts_with('の') {
        rest
    } else {
        name
    }
}

/// Words that parentheses add to a name to say what it is, not how to read it.
const NOT_READINGS: &[&str] = &[
    "アニメ",
    "ゲーム",
    "マンガ",
    "コミック",
    "ドラマ",
    "リメイク",
    "オリジナル",
    "ボス",
    "ヒロイン",
    "ロボット",
    "ライバル",
    "キャラクター",
];

pub fn is_kana(text: &str) -> bool {
    text.chars().any(|c| ('ぁ'..='ヿ').contains(&c))
        && text
            .chars()
            .all(|c| ('ぁ'..='ヿ').contains(&c) || " =・".contains(c))
}

/// Katakana as hiragana, without the marks between the parts of a name.
fn sounds(text: &str) -> String {
    text.chars()
        .filter(|c| !" =・゠".contains(*c))
        .map(|c| match c {
            'ァ'..='ヶ' => char::from_u32(u32::from(c) - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Whether kana in parentheses can be how `name` is read. A name written in kana is read as
/// written, so other words are about something else.
pub fn is_reading_of(name: &str, kana: &str) -> bool {
    if is_kana(name) {
        sounds(name) == sounds(kana)
    } else {
        !NOT_READINGS.contains(&kana)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_keep_their_colons_and_slashes() {
        for term in ["甲<a:b>乙", "甲[https://x]乙", "甲(a:b)乙", "甲【a/b】乙"] {
            assert_eq!(split_outside_brackets(term, &[':', '/']), [term]);
        }
        assert_eq!(
            split_outside_brackets("身長<150:説明", &[':']),
            ["身長<150", "説明"]
        );
    }

    #[test]
    fn a_voice_credit_goes_and_names_with_the_word_stay() {
        for (term, name) in [
            ("青空 声:誰か", "青空"),
            ("青空声 - 誰か", "青空"),
            ("青空 - 声:誰か", "青空"),
            ("青空 CV.誰か", "青空"),
            ("青空 CV:誰か", "青空"),
            ("青空 C.V.:誰か", "青空"),
            ("青空 C.V. 誰か", "青空"),
            ("青空 英語音声:誰か", "青空"),
            ("青空 声優:誰か", "青空"),
            ("青空:声;誰か", "青空"),
            ("青空 日本語音声:誰か", "青空"),
            ("日本語音声:誰か", ""),
            ("天の声:説明", "天の声:説明"),
            ("謎の声", "謎の声"),
            ("歌声:説明", "歌声:説明"),
            ("SCV-13", "SCV-13"),
            ("英語版声優:誰か", "英語版声優:誰か"),
            ("青空(声:誰か)", "青空(声:誰か)"),
            ("声:誰か", ""),
        ] {
            assert_eq!(without_voice_credit(term), name, "{term}");
        }
    }

    #[test]
    fn notes_marks_and_epithets_leave_the_name() {
        for (written, name) in [
            ("青空※名前は変更できる", Some("青空")),
            ("※ 青空", Some("青空")),
            ("*青空", Some("青空")),
            ("☆★青空", Some("青空")),
            ("☆青空☆", Some("青空")),
            ("ラブ☆", Some("ラブ☆")),
            ("∀ガンダム", Some("∀ガンダム")),
            ("《青空》", Some("青空")),
            ("〝青空〟", Some("青空")),
            ("《星の魔女》青空", Some("青空")),
            ("《貴族》のマルタ", Some("《貴族》のマルタ")),
            ("《嵐》卿", Some("《嵐》卿")),
            ("???", None),
            ("※", None),
        ] {
            assert_eq!(tidy(written).as_deref(), name, "{written}");
        }
    }

    #[test]
    fn other_words_are_no_reading_of_a_name() {
        assert!(is_reading_of("青空", "あおぞら"));
        assert!(is_reading_of("ヒカリ・ソラ", "ひかりそら"));
        assert!(!is_reading_of("ホットマン", "アニメ"));
        assert!(!is_reading_of("しずか", "かかずゆみ"));
        assert!(!is_reading_of("先輩赤血球", "アニメ"));
    }
}
