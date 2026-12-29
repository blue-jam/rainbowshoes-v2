//! What may be saved from a product's own page, and what the crawler reads next.

// Planning stubs: the bodies and proofs are written after the plan is approved.
#![allow(unused_variables)]

use vstd::prelude::*;

verus! {

/// The longest text about a product that is saved, in characters.
pub open spec fn longest_text() -> nat {
    20_000
}

/// CRAWL-3: 商品 ID があり、文章が1文字以上2万字以下なら保存できる。
pub open spec fn the_text_can_be_saved(id: Seq<char>, text: Seq<char>) -> bool {
    &&& id.len() >= 1
    &&& 1 <= text.len() <= longest_text()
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

/// CRAWL-4: 新着の一覧、詳細ページ、作品ごとの一覧の順に読む。今日の残りが新着の一覧の
/// ための回数だけなら、新着の一覧のほかは読まない。
pub open spec fn the_next_read_follows_the_priority(
    arrivals_due: bool,
    room_for_others: bool,
    detail_waiting: bool,
    work_waiting: bool,
    next: NextRead,
) -> bool {
    next == if arrivals_due {
        NextRead::NewArrivals
    } else if room_for_others && detail_waiting {
        NextRead::Detail
    } else if room_for_others && work_waiting {
        NextRead::Work
    } else {
        NextRead::Nothing
    }
}

// TRUSTED: planning stub; proven after the plan is approved.
#[verifier::external_body]
pub fn can_save_text(id: &str, text: &str) -> (answer: bool)
    ensures
        // 文章が空か2万字超なら、何も保存しない
        the_answer_says_whether_the_text_can_be_saved(answer, id@, text@),
{
    unimplemented!()
}

// TRUSTED: planning stub; proven after the plan is approved.
#[verifier::external_body]
pub fn next_read(
    arrivals_due: bool,
    room_for_others: bool,
    detail_waiting: bool,
    work_waiting: bool,
) -> (next: NextRead)
    ensures
        // 新着の一覧、詳細ページ、作品ごとの一覧の順に読み、残りが新着の分だけなら新着の一覧だけを読む
        the_next_read_follows_the_priority(
            arrivals_due,
            room_for_others,
            detail_waiting,
            work_waiting,
            next,
        ),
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
            assert(the_text_can_be_saved(id, text(1)));
            assert(the_text_can_be_saved(id, text(20_000)));
            assert(!the_text_can_be_saved(id, text(20_001)));
            assert(!the_text_can_be_saved(Seq::<char>::empty(), text(1)));
            assert(the_answer_says_whether_the_text_can_be_saved(true, id, text(1)));
            assert(!the_answer_says_whether_the_text_can_be_saved(true, id, text(0)));
            assert(the_answer_says_whether_the_text_can_be_saved(false, id, text(0)));
        }
    }

    /// pdd_spot: the new arrivals come first, then a product's page, then a work's listing.
    #[test]
    fn spot_the_order_of_reading() {
        proof {
            assert(the_next_read_follows_the_priority(true, true, true, true, NextRead::NewArrivals));
            assert(the_next_read_follows_the_priority(false, true, true, true, NextRead::Detail));
            assert(the_next_read_follows_the_priority(false, true, false, true, NextRead::Work));
            assert(the_next_read_follows_the_priority(false, true, false, false, NextRead::Nothing));
        }
    }

    /// pdd_spot: what is left for the new arrivals is not used for anything else.
    #[test]
    fn spot_the_new_arrivals_keep_their_requests() {
        proof {
            assert(the_next_read_follows_the_priority(false, false, true, true, NextRead::Nothing));
            assert(the_next_read_follows_the_priority(true, false, true, true, NextRead::NewArrivals));
        }
    }

    /// pdd_refute: a work's listing is not read while a product's page waits.
    #[cfg(pdd_refute = "work_before_detail")]
    #[test]
    fn refute_work_before_detail() {
        proof {
            assert(the_next_read_follows_the_priority(false, true, true, true, NextRead::Work));
        }
    }

    } // verus!
}
