//! What may be saved from a product's own page, and what the crawler reads next.

// Planning stubs: the bodies and proofs are written after the plan is approved.
#![allow(unused_variables)]

use vstd::prelude::*;

verus! {

/// The longest text about a product that is saved, in characters.
pub open spec fn longest_text() -> nat {
    20_000
}

/// Unicode's White_Space. Other characters that show nothing count as text.
pub open spec fn is_blank(c: char) -> bool {
    ||| '\u{9}' <= c <= '\u{d}'
    ||| c == ' '
    ||| c == '\u{85}'
    ||| c == '\u{a0}'
    ||| c == '\u{1680}'
    ||| '\u{2000}' <= c <= '\u{200a}'
    ||| c == '\u{2028}'
    ||| c == '\u{2029}'
    ||| c == '\u{202f}'
    ||| c == '\u{205f}'
    ||| c == '\u{3000}'
}

/// Some character of the text is not blank.
pub open spec fn has_something_to_read(text: Seq<char>) -> bool {
    exists|i: int| 0 <= i < text.len() && !is_blank(#[trigger] text[i])
}

/// The text holds no NUL, which the database can't store.
pub open spec fn holds_no_nul(text: Seq<char>) -> bool {
    forall|i: int| 0 <= i < text.len() ==> #[trigger] text[i] != '\0'
}

/// CRAWL-3: 商品 ID があり、文章が2万字以下で、空白でない文字を含み、NUL を含まなければ保存できる。
pub open spec fn the_text_can_be_saved(id: Seq<char>, text: Seq<char>) -> bool {
    &&& id.len() >= 1
    &&& text.len() <= longest_text()
    &&& has_something_to_read(text)
    &&& holds_no_nul(text)
}

/// The answer says whether the text can be saved.
pub open spec fn the_answer_says_whether_the_text_can_be_saved(
    answer: bool,
    id: Seq<char>,
    text: Seq<char>,
) -> bool {
    answer == the_text_can_be_saved(id, text)
}

/// What the crawler reads next.
#[derive(Clone, Copy)]
pub enum NextRead {
    NewArrivals,
    Detail,
    Work,
    Nothing,
}

/// The requests of the day kept back besides one for each hour left.
pub open spec fn spare_requests() -> int {
    2
}

/// What the shop's records say at the moment of choosing.
#[derive(Clone, Copy)]
pub struct ShopDay {
    /// The shop refused, and no person has let the crawl run again.
    pub stopped: bool,
    /// The requests sent today (JST).
    pub requests: u32,
    /// The hour of the day (JST).
    pub hour: u32,
    /// The new arrivals have not been read for their interval.
    pub arrivals_due: bool,
}

/// Today's requests left exceed those kept for the new arrivals: one an hour and the spare.
pub open spec fn there_is_room_for_others(day: ShopDay, limit: u32) -> bool {
    day.requests < limit - (24 - day.hour) - spare_requests()
}

/// The page the priority picks.
pub open spec fn the_next_read_of(
    day: ShopDay,
    limit: u32,
    detail_waiting: bool,
    work_waiting: bool,
) -> NextRead {
    if day.stopped || day.requests >= limit {
        NextRead::Nothing
    } else if day.arrivals_due {
        NextRead::NewArrivals
    } else if there_is_room_for_others(day, limit) && detail_waiting {
        NextRead::Detail
    } else if there_is_room_for_others(day, limit) && work_waiting {
        NextRead::Work
    } else {
        NextRead::Nothing
    }
}

/// CRAWL-4: 停止中か1日の上限に達したら何も読まない。新着の一覧、詳細ページ、作品ごとの
/// 一覧の順に読み、今日の残りが新着の一覧のための回数だけなら、ほかは読まない。
pub open spec fn the_next_read_follows_the_priority(
    day: ShopDay,
    limit: u32,
    detail_waiting: bool,
    work_waiting: bool,
    next: NextRead,
) -> bool {
    next == the_next_read_of(day, limit, detail_waiting, work_waiting)
}

// TRUSTED: planning stub; proven after the plan is approved.
#[verifier::external_body]
pub fn can_save_text(id: &str, text: &str) -> (answer: bool)
    ensures
        // 文章が空白だけか、NUL を含むか、2万字超なら、何も保存しない
        the_answer_says_whether_the_text_can_be_saved(answer, id@, text@),
{
    unimplemented!()
}

/// `detail_waiting`: some product has no saved text, has fewer than 5 tries and was not tried
/// today.
/// `work_waiting`: some work's listing is due.
// TRUSTED: planning stub; proven after the plan is approved.
#[verifier::external_body]
pub fn next_read(day: ShopDay, limit: u32, detail_waiting: bool, work_waiting: bool) -> (next:
    NextRead)
    ensures
        // 停止中か上限なら読まず、新着、詳細、作品の順に読み、残りが新着の分だけなら新着だけを読む
        the_next_read_follows_the_priority(day, limit, detail_waiting, work_waiting, next),
{
    unimplemented!()
}

} // verus!

#[cfg(test)]
mod spots {
    use super::*;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// pdd_spot: a text of 1 to 20,000 characters can be saved, for a product that has an ID.
    #[test]
    fn spot_the_lengths_that_can_be_saved() {
        proof {
            reveal_strlit("1");
            let id = "1"@;
            let text = |n: nat| Seq::new(n, |i: int| 'a');
            assert(!the_text_can_be_saved(id, text(0)));
            assert(text(1)[0] == 'a');
            assert(the_text_can_be_saved(id, text(1)));
            assert(text(20_000)[0] == 'a');
            assert(the_text_can_be_saved(id, text(20_000)));
            assert(!the_text_can_be_saved(id, text(20_001)));
            assert(!the_text_can_be_saved(Seq::<char>::empty(), text(1)));
            assert(the_answer_says_whether_the_text_can_be_saved(true, id, text(1)));
            assert(!the_answer_says_whether_the_text_can_be_saved(true, id, text(0)));
            assert(the_answer_says_whether_the_text_can_be_saved(false, id, text(0)));
        }
    }

    /// pdd_spot: a text of line breaks and spaces only, or with a NUL, can't be saved.
    #[test]
    fn spot_a_blank_text_is_not_saved() {
        proof {
            reveal_strlit("1");
            let id = "1"@;
            assert(!the_text_can_be_saved(id, seq!['\n']));
            assert(!the_text_can_be_saved(id, seq![' ', '\u{3000}', '\r', '\n']));
            assert(!the_text_can_be_saved(id, seq!['a', '\0']));
            assert(!the_text_can_be_saved(id, seq!['\0', 'a']));
            // the ends of each range of blank characters
            assert(is_blank('\t') && is_blank('\r'));
            assert(is_blank('\u{2000}') && is_blank('\u{200a}'));
            assert(is_blank(' ') && is_blank('\u{85}') && is_blank('\u{a0}'));
            assert(is_blank('\u{1680}') && is_blank('\u{2028}') && is_blank('\u{2029}'));
            assert(is_blank('\u{202f}') && is_blank('\u{205f}') && is_blank('\u{3000}'));
            let spaced = seq!['\n', 'a', '\n'];
            assert(!is_blank(spaced[1]));
            assert(the_text_can_be_saved(id, spaced));
        }
    }

    /// pdd_spot: the new arrivals come first, then a product's page, then a work's listing.
    #[test]
    fn spot_the_order_of_reading() {
        proof {
            let due = ShopDay { stopped: false, requests: 0, hour: 0, arrivals_due: true };
            let day = ShopDay { arrivals_due: false, ..due };
            assert(the_next_read_follows_the_priority(due, 1000, true, true, NextRead::NewArrivals));
            assert(the_next_read_follows_the_priority(day, 1000, true, true, NextRead::Detail));
            assert(the_next_read_follows_the_priority(day, 1000, false, true, NextRead::Work));
            assert(the_next_read_follows_the_priority(day, 1000, false, false, NextRead::Nothing));
        }
    }

    /// pdd_spot: what is left for the new arrivals is not used for anything else. At 0:00 they
    /// keep 24 requests and 2 spare ones.
    #[test]
    fn spot_the_new_arrivals_keep_their_requests() {
        proof {
            let day = ShopDay { stopped: false, requests: 973, hour: 0, arrivals_due: false };
            assert(the_next_read_follows_the_priority(day, 1000, true, true, NextRead::Detail));
            let full = ShopDay { requests: 974, ..day };
            assert(the_next_read_follows_the_priority(full, 1000, true, true, NextRead::Nothing));
            let due = ShopDay { arrivals_due: true, ..full };
            assert(the_next_read_follows_the_priority(due, 1000, true, true, NextRead::NewArrivals));
            let later = ShopDay { hour: 23, ..full };
            assert(the_next_read_follows_the_priority(later, 1000, true, true, NextRead::Detail));
        }
    }

    /// pdd_spot: a stopped shop, or one at its limit of the day, is not read at all.
    #[test]
    fn spot_a_stopped_or_used_up_shop_is_not_read() {
        proof {
            let stopped = ShopDay { stopped: true, requests: 0, hour: 0, arrivals_due: true };
            assert(the_next_read_follows_the_priority(stopped, 1000, true, true, NextRead::Nothing));
            let used_up = ShopDay { stopped: false, requests: 1000, ..stopped };
            assert(the_next_read_follows_the_priority(used_up, 1000, true, true, NextRead::Nothing));
            let one_left = ShopDay { requests: 999, ..used_up };
            assert(the_next_read_follows_the_priority(
                one_left,
                1000,
                true,
                true,
                NextRead::NewArrivals,
            ));
        }
    }

    /// pdd_refute: a work's listing is not read while a product's page waits.
    #[cfg(pdd_refute = "work_before_detail")]
    #[test]
    fn refute_work_before_detail() {
        proof {
            let day = ShopDay { stopped: false, requests: 0, hour: 0, arrivals_due: false };
            assert(the_next_read_follows_the_priority(day, 1000, true, true, NextRead::Work));
        }
    }

    } // verus!
}
