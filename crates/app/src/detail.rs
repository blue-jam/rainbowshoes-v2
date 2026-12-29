//! Reads one product's own page on a shop and saves what it says about the product.

// Planning stubs: the bodies and proofs are written after the plan is approved.
#![allow(unused_variables, unused_imports, dead_code)]

use vstd::prelude::*;

use crate::crawl::Crawler;

verus! {

/// One outside step of reading a product's page. Only the proof sees these.
pub ghost enum DetailStep {
    /// The product ID the page shows, or `None` when the page was not fetched or not readable.
    Fetched(Option<Seq<char>>),
    Saved(bool),
}

/// How the reading of one product's page ended.
#[derive(Clone, Copy)]
pub enum DetailOutcome {
    FetchFailed,
    OtherProduct,
    SaveFailed,
    Committed,
}

/// One product page: the ID it shows and the text about the product.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct DetailPage {
    product_id: String,
    description: String,
}

impl Crawler {
    /// The outside steps run so far while reading product pages, in order.
    pub uninterp spec fn detail_steps(&self) -> Seq<DetailStep>;

    /// The ID of the product whose page is to be read.
    pub uninterp spec fn asked(&self) -> Seq<char>;
}

impl DetailPage {
    /// The product ID the page shows.
    pub uninterp spec fn product(&self) -> Seq<char>;
}

/// The outside steps each outcome stands for, `asked` being the product whose page was wanted.
pub open spec fn the_detail_steps_of_the_outcome(
    outcome: DetailOutcome,
    ran: Seq<DetailStep>,
    asked: Seq<char>,
) -> bool {
    match outcome {
        DetailOutcome::FetchFailed => ran == seq![DetailStep::Fetched(None)],
        DetailOutcome::OtherProduct => exists|shown: Seq<char>|
            shown != asked && ran == #[trigger] seq![DetailStep::Fetched(Some(shown))],
        DetailOutcome::SaveFailed => ran == seq![
            DetailStep::Fetched(Some(asked)),
            DetailStep::Saved(false),
        ],
        DetailOutcome::Committed => ran == seq![
            DetailStep::Fetched(Some(asked)),
            DetailStep::Saved(true),
        ],
    }
}

/// The outcome is the one the steps that ran stand for.
pub open spec fn the_detail_outcome_reports_the_steps_that_ran(
    outcome: DetailOutcome,
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    asked: Seq<char>,
) -> bool {
    exists|ran: Seq<DetailStep>|
        {
            &&& after == #[trigger] (before + ran)
            &&& the_detail_steps_of_the_outcome(outcome, ran, asked)
        }
}

/// The page shows the product that was asked for.
pub open spec fn is_the_asked_products_page(shown: Seq<char>, asked: Seq<char>) -> bool {
    shown == asked
}

/// The fetch was recorded with the product the page shows.
pub open spec fn the_detail_fetch_was_recorded(
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    page: Option<DetailPage>,
) -> bool {
    after == before.push(
        DetailStep::Fetched(
            match page {
                Some(p) => Some(p.product()),
                None => None,
            },
        ),
    )
}

/// The step was recorded, saying whether the save was committed.
pub open spec fn the_detail_save_was_recorded(
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    ok: bool,
) -> bool {
    after == before.push(DetailStep::Saved(ok))
}

// TRUSTED: planning stub. To be: returns a page only when robots.txt allows the address, the shop
// rested its interval, the response arrived, and the page names its product and holds a text about
// it that is neither empty nor too long.
#[verifier::external_body]
pub async fn fetch_detail(crawler: &mut Crawler) -> (page: Option<DetailPage>)
    ensures
        // ページは、robots.txt が許すものだけを、一覧と同じ間隔と1日の上限の中で取得する
        // 説明の欄の本文、仕様、特典を文章として読み、欄がないか空か長すぎれば読めなかったことにする
        the_detail_fetch_was_recorded(old(crawler).detail_steps(), final(crawler).detail_steps(), page),
        final(crawler).asked() == old(crawler).asked(),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: copies the ID of the product to read.
#[verifier::external_body]
pub fn asked_id(crawler: &Crawler) -> (id: String)
    ensures
        id@ == crawler.asked(),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: copies the ID the page shows.
#[verifier::external_body]
pub fn shown_id(page: &DetailPage) -> (id: String)
    ensures
        id@ == page.product(),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: writes the page's text to the offer of that product alone, in one
// transaction, and returns true only after the commit was confirmed.
#[verifier::external_body]
pub async fn save_detail(crawler: &mut Crawler, page: &DetailPage) -> (committed: bool)
    requires
        is_the_asked_products_page(page.product(), old(crawler).asked()),
    ensures
        the_detail_save_was_recorded(
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            committed,
        ),
        final(crawler).asked() == old(crawler).asked(),
{
    unimplemented!()
}

/// The reading of one product's page.
// TRUSTED: planning stub; proven after the plan is approved.
#[verifier::external_body]
pub async fn crawl_detail(crawler: &mut Crawler) -> (outcome: DetailOutcome)
    ensures
        // ページを読めなかった場合は、何も保存しない
        // ページの商品 ID が頼んだ商品と違う場合は、何も保存しない
        // 保存を呼ぶのは1回だけで、「成功」はコミットできたときだけ返す
        the_detail_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            old(crawler).asked(),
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

    /// The outcome is consistent with exactly these steps from an empty history.
    spec fn reports(outcome: DetailOutcome, ran: Seq<DetailStep>, asked: Seq<char>) -> bool {
        the_detail_outcome_reports_the_steps_that_ran(
            outcome,
            Seq::<DetailStep>::empty(),
            Seq::<DetailStep>::empty() + ran,
            asked,
        )
    }

    /// pdd_spot: a page that was not read saves nothing and is not a success.
    #[test]
    fn spot_an_unread_page_is_not_a_success() {
        proof {
            reveal_strlit("1");
            let asked = "1"@;
            let ran = seq![DetailStep::Fetched(None)];
            assert(reports(DetailOutcome::FetchFailed, ran, asked));
            assert(!reports(DetailOutcome::Committed, ran, asked)) by {
                assert forall|other: Seq<DetailStep>|
                    Seq::<DetailStep>::empty() + ran == #[trigger] (Seq::<DetailStep>::empty() + other)
                    implies !the_detail_steps_of_the_outcome(DetailOutcome::Committed, other, asked) by {
                    assert(other =~= ran);
                }
            }
        }
    }

    /// pdd_spot: the page of product 2 is not saved when product 1 was asked for.
    #[test]
    fn spot_another_products_page_is_not_saved() {
        proof {
            reveal_strlit("1");
            reveal_strlit("2");
            assert("1"@[0] != "2"@[0]);
            assert(!is_the_asked_products_page("2"@, "1"@));
            assert(is_the_asked_products_page("1"@, "1"@));
            assert(reports(DetailOutcome::OtherProduct, seq![DetailStep::Fetched(Some("2"@))], "1"@));
            assert(!the_detail_steps_of_the_outcome(
                DetailOutcome::Committed,
                seq![DetailStep::Fetched(Some("2"@)), DetailStep::Saved(true)],
                "1"@,
            )) by {
                let wrong = seq![DetailStep::Fetched(Some("2"@)), DetailStep::Saved(true)];
                let right = seq![DetailStep::Fetched(Some("1"@)), DetailStep::Saved(true)];
                assert(wrong[0] != right[0]);
            }
        }
    }

    /// pdd_spot: a failed commit is not a success, a confirmed one is.
    #[test]
    fn spot_only_a_commit_is_a_success() {
        proof {
            reveal_strlit("1");
            let asked = "1"@;
            let failed = seq![DetailStep::Fetched(Some(asked)), DetailStep::Saved(false)];
            let done = seq![DetailStep::Fetched(Some(asked)), DetailStep::Saved(true)];
            assert(reports(DetailOutcome::SaveFailed, failed, asked));
            assert(reports(DetailOutcome::Committed, done, asked));
            assert(!the_detail_steps_of_the_outcome(DetailOutcome::Committed, failed, asked)) by {
                assert(failed[1] != done[1]);
            }
        }
    }

    /// pdd_spot: the asked product's own page is never reported as another product's.
    #[test]
    fn spot_the_asked_page_is_not_another_product() {
        proof {
            reveal_strlit("1");
            let asked = "1"@;
            let ran = seq![DetailStep::Fetched(Some(asked))];
            assert(!the_detail_steps_of_the_outcome(DetailOutcome::OtherProduct, ran, asked)) by {
                assert forall|shown: Seq<char>|
                    ran == #[trigger] seq![DetailStep::Fetched(Some(shown))] implies shown == asked by {
                    assert(ran[0] == DetailStep::Fetched(Some(shown)));
                }
            }
        }
    }

    /// pdd_spot: every outside step is recorded.
    #[test]
    fn spot_the_steps_are_recorded() {
        proof {
            let before = Seq::<DetailStep>::empty();
            assert(the_detail_fetch_was_recorded(before, before.push(DetailStep::Fetched(None)), None));
            assert(the_detail_save_was_recorded(before, before.push(DetailStep::Saved(true)), true));
        }
    }

    /// pdd_refute: a page that was not read is not saved.
    #[cfg(pdd_refute = "unread_page_is_saved")]
    #[test]
    fn refute_unread_page_is_saved() {
        proof {
            reveal_strlit("1");
            let ran = seq![DetailStep::Fetched(None), DetailStep::Saved(true)];
            assert(reports(DetailOutcome::FetchFailed, ran, "1"@));
        }
    }

    } // verus!
}
