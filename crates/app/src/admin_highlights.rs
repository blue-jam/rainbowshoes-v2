//! UTF-16 highlight range computation for matched candidate terms (plans/m3-review.md).

use std::collections::BTreeSet;

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{canonical_combining_class, compose, decompose_compatible};
use utoipa::ToSchema;

/// One highlighted occurrence of a candidate term, using UTF-16 code unit offsets `[start, end)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, ToSchema)]
pub struct HighlightRange {
    pub field: String,
    pub start: usize,
    pub end: usize,
    pub term: String,
}

/// Minimal candidate descriptor needed to compute highlights.
pub struct HighlightCandidate<'a> {
    pub field: &'a str,
    pub term: &'a str,
    pub added_manually: bool,
}

#[derive(Clone, Copy)]
struct NormChar {
    ch: char,
    utf16_start: usize,
    utf16_end: usize,
}

fn normalize_text_with_utf16_spans(text: &str) -> Vec<NormChar> {
    // Perform NFKC while carrying source spans through decomposition, ordering, and composition.
    let mut decomposed: Vec<NormChar> = Vec::new();
    let mut marks_start = 0;
    let mut utf16_start = 0;
    for ch in text.chars() {
        let utf16_end = utf16_start + ch.len_utf16();
        decompose_compatible(ch, |ch| {
            if canonical_combining_class(ch) == 0 {
                decomposed[marks_start..].sort_by_key(|mark| canonical_combining_class(mark.ch));
                marks_start = decomposed.len() + 1;
            }
            decomposed.push(NormChar {
                ch,
                utf16_start,
                utf16_end,
            });
        });
        utf16_start = utf16_end;
    }
    decomposed[marks_start..].sort_by_key(|mark| canonical_combining_class(mark.ch));

    let mut composed: Vec<NormChar> = Vec::with_capacity(decomposed.len());
    let mut starter: Option<usize> = None;
    let mut last_class = 0;
    for part in decomposed {
        let class = canonical_combining_class(part.ch);
        if let Some(index) = starter
            && (last_class == 0 || last_class < class)
            && let Some(ch) = compose(composed[index].ch, part.ch)
        {
            let previous = &mut composed[index];
            previous.ch = ch;
            previous.utf16_start = previous.utf16_start.min(part.utf16_start);
            previous.utf16_end = previous.utf16_end.max(part.utf16_end);
            continue;
        }
        if class == 0 {
            starter = Some(composed.len());
        }
        last_class = class;
        composed.push(part);
    }
    composed.retain(|part| !part.ch.is_whitespace());
    for part in &mut composed {
        part.ch = part.ch.to_ascii_lowercase();
    }
    composed
}

fn normalize_term(term: &str) -> Vec<char> {
    term.nfkc()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Computes deduplicated, sorted UTF-16 highlight ranges `[start, end)` for all non-manual
/// candidates against `product_name` and optional `detail_text`.
pub fn compute_highlights(
    product_name: &str,
    detail_text: Option<&str>,
    candidates: &[HighlightCandidate<'_>],
) -> Vec<HighlightRange> {
    let norm_name = normalize_text_with_utf16_spans(product_name);
    let norm_detail = detail_text.map(normalize_text_with_utf16_spans);
    let mut unique: BTreeSet<(String, usize, usize, String)> = BTreeSet::new();

    for cand in candidates {
        if cand.added_manually {
            continue;
        }
        let haystack = match cand.field {
            "product_name" => &norm_name,
            "detail" => match norm_detail.as_ref() {
                Some(h) => h,
                None => continue,
            },
            _ => continue,
        };
        let needle = normalize_term(cand.term);
        if needle.is_empty() || needle.len() > haystack.len() {
            continue;
        }
        let mut pos: usize = 0;
        while pos + needle.len() <= haystack.len() {
            let matched = (0..needle.len()).all(|k| haystack[pos + k].ch == needle[k]);
            if matched {
                let first = haystack[pos];
                let (start, end) = haystack[pos + 1..pos + needle.len()].iter().fold(
                    (first.utf16_start, first.utf16_end),
                    |(start, end), part| (start.min(part.utf16_start), end.max(part.utf16_end)),
                );
                unique.insert((cand.field.to_owned(), start, end, cand.term.to_owned()));
                pos += needle.len();
            } else {
                pos += 1;
            }
        }
    }

    unique
        .into_iter()
        .map(|(field, start, end, term)| HighlightRange {
            field,
            start,
            end,
            term,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16_slice(s: &str, start: usize, end: usize) -> String {
        let units: Vec<u16> = s.encode_utf16().collect();
        String::from_utf16(&units[start..end]).unwrap()
    }

    #[test]
    fn highlights_surrogate_pairs_and_japanese_with_utf16_offsets() {
        let name = "😀星乃 咲良アクリルスタンド😀星乃咲良";
        let detail = "新作✨ Alice & ALICE グッズ";
        let cands = vec![
            HighlightCandidate {
                field: "product_name",
                term: "星乃咲良",
                added_manually: false,
            },
            HighlightCandidate {
                field: "detail",
                term: "alice",
                added_manually: false,
            },
            HighlightCandidate {
                field: "detail",
                term: "Alice",
                added_manually: true,
            },
        ];
        let ranges = compute_highlights(name, Some(detail), &cands);
        assert_eq!(ranges.len(), 4);
        // Sorted by (field, start, end, term): "detail" comes before "product_name".
        assert_eq!(ranges[0].field, "detail");
        assert_eq!(utf16_slice(detail, ranges[0].start, ranges[0].end), "Alice");
        assert_eq!(ranges[1].field, "detail");
        assert_eq!(utf16_slice(detail, ranges[1].start, ranges[1].end), "ALICE");
        assert_eq!(ranges[2].field, "product_name");
        assert_eq!(
            utf16_slice(name, ranges[2].start, ranges[2].end),
            "星乃 咲良"
        );
        assert_eq!(ranges[3].field, "product_name");
        assert_eq!(
            utf16_slice(name, ranges[3].start, ranges[3].end),
            "星乃咲良"
        );
    }

    #[test]
    fn handles_nfkc_expansion_and_missing_detail_and_empty_terms() {
        let name = "㈱レインボー";
        let cands = vec![
            HighlightCandidate {
                field: "product_name",
                term: "株",
                added_manually: false,
            },
            HighlightCandidate {
                field: "detail",
                term: "レインボー",
                added_manually: false,
            },
            HighlightCandidate {
                field: "product_name",
                term: "   ",
                added_manually: false,
            },
        ];
        let ranges = compute_highlights(name, None, &cands);
        assert_eq!(ranges.len(), 1);
        assert_eq!(utf16_slice(name, ranges[0].start, ranges[0].end), "㈱");
    }

    #[test]
    fn maps_nfkc_composition_and_reordered_marks_to_original_utf16() {
        let name = "😀ｶﾞ A\u{0315}\u{0300}";
        for (term, expected) in [("ガ", (2, 4)), ("À\u{0315}", (5, 8))] {
            let ranges = compute_highlights(
                name,
                None,
                &[HighlightCandidate {
                    field: "product_name",
                    term,
                    added_manually: false,
                }],
            );
            assert_eq!(ranges.len(), 1);
            assert_eq!((ranges[0].start, ranges[0].end), expected);
        }
    }

    #[test]
    fn non_overlapping_greedy_and_deduplicated() {
        let name = "aaaa";
        let cands = vec![
            HighlightCandidate {
                field: "product_name",
                term: "aa",
                added_manually: false,
            },
            HighlightCandidate {
                field: "product_name",
                term: "aa",
                added_manually: false,
            },
        ];
        let ranges = compute_highlights(name, None, &cands);
        assert_eq!(
            ranges,
            vec![
                HighlightRange {
                    field: "product_name".into(),
                    start: 0,
                    end: 2,
                    term: "aa".into(),
                },
                HighlightRange {
                    field: "product_name".into(),
                    start: 2,
                    end: 4,
                    term: "aa".into(),
                },
            ]
        );
    }
}
