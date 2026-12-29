//! Reads one product's own page on a shop and saves what it says about the product.

// Planning stubs: the bodies and proofs are written after the plan is approved.
#![allow(unused_variables, unused_imports, dead_code)]

use vstd::prelude::*;

use crate::crawl::Crawler;
// Only the planned body calls this.
#[allow(unused_imports)]
use rainbowshoes_domain::detail::can_save_text;
#[cfg(verus_only)]
use rainbowshoes_domain::detail::the_text_can_be_saved;

verus! {

/// One outside step of reading a product's page. Only the proof sees these.
pub ghost enum DetailStep {
    /// The product asked for, and the ID and text the page shows. `None` when the page was not
    /// fetched or not readable.
    Fetched(Seq<char>, Option<(Seq<char>, Seq<char>)>),
    /// The product written to, the text, and whether the save was committed.
    Saved(Seq<char>, Seq<char>, bool),
}

/// How the reading of one product's page ended.
#[derive(Clone, Copy)]
pub enum DetailOutcome {
    FetchFailed,
    OtherProduct,
    Unusable,
    SaveFailed,
    Committed,
}

/// One product page: the ID it shows and the text about the product.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct DetailPage {
    product_id: String,
    text: String,
}

impl Crawler {
    /// The outside steps run so far while reading product pages, in order. Kept apart from
    /// `steps`, which is the history of the listings.
    pub uninterp spec fn detail_steps(&self) -> Seq<DetailStep>;
}

impl DetailPage {
    /// The product ID the page shows.
    pub uninterp spec fn product(&self) -> Seq<char>;

    /// The text about the product.
    pub uninterp spec fn text(&self) -> Seq<char>;
}

/// The outside steps each outcome stands for, `asked` being the product whose page was wanted.
pub open spec fn the_detail_steps_of_the_outcome(
    outcome: DetailOutcome,
    ran: Seq<DetailStep>,
    asked: Seq<char>,
) -> bool {
    match outcome {
        DetailOutcome::FetchFailed => ran == seq![DetailStep::Fetched(asked, None)],
        DetailOutcome::OtherProduct => exists|shown: Seq<char>, text: Seq<char>|
            shown != asked && ran == #[trigger] seq![DetailStep::Fetched(asked, Some((shown, text)))],
        DetailOutcome::Unusable => exists|text: Seq<char>|
            !the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
            ],
        DetailOutcome::SaveFailed => exists|text: Seq<char>|
            the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, false),
            ],
        DetailOutcome::Committed => exists|text: Seq<char>|
            the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, true),
            ],
    }
}

/// CRAWL-2: ページを読めないか、別の商品のページか、文章を保存できなければ何も保存しない。
/// 保存は頼んだ商品にそのページの文章で1回だけ呼び、コミットできたときだけ「成功」を返す。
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

/// The page shows the product asked for, and its text can be saved.
pub open spec fn the_page_is_ready_to_save(
    asked: Seq<char>,
    shown: Seq<char>,
    text: Seq<char>,
) -> bool {
    &&& shown == asked
    &&& the_text_can_be_saved(asked, text)
}

/// The fetch was recorded with the product asked for and what the page shows.
pub open spec fn the_detail_fetch_was_recorded(
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    asked: Seq<char>,
    page: Option<DetailPage>,
) -> bool {
    after == before.push(
        DetailStep::Fetched(
            asked,
            match page {
                Some(p) => Some((p.product(), p.text())),
                None => None,
            },
        ),
    )
}

/// The save was recorded with what it wrote and whether it was committed.
pub open spec fn the_detail_save_was_recorded(
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    asked: Seq<char>,
    text: Seq<char>,
    ok: bool,
) -> bool {
    after == before.push(DetailStep::Saved(asked, text, ok))
}

/// The string is the ID the page shows.
pub open spec fn is_the_shown_id(id: Seq<char>, page: DetailPage) -> bool {
    id == page.product()
}

/// The string is the page's text.
pub open spec fn is_the_pages_text(text: Seq<char>, page: DetailPage) -> bool {
    text == page.text()
}

// TRUSTED: planning stub. To be: asks for the page of this product only when robots.txt allows the
// address, after the shop's interval and within the day's limit; asks for no image and follows no
// redirect; a refusal or a page that asks for a person stops the crawl. It returns a page only
// when the response arrived, the page names its product in `og:url` and holds the block of the
// description. The text is that whole block but the company's logo, one line to each block
// element. The `ensures` states none of this; tests against a stand-in shop check it.
#[verifier::external_body]
pub async fn fetch_detail(crawler: &mut Crawler, product_id: &str) -> (page: Option<DetailPage>)
    ensures
        // ページは一覧と同じ約束で取得し、説明の欄の文章全体を読み、欄がなければ読めなかったことにする
        the_detail_fetch_was_recorded(
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
            page,
        ),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: copies the ID the page shows.
#[verifier::external_body]
pub fn shown_id(page: &DetailPage) -> (id: String)
    ensures
        is_the_shown_id(id@, *page),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: copies the page's text.
#[verifier::external_body]
pub fn page_text(page: &DetailPage) -> (text: String)
    ensures
        is_the_pages_text(text@, *page),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: writes the page's text to the one `amnibus` offer of this product
// and changes no other column (the caller records the try and its day before the fetch); returns
// true only when exactly that row was written and the commit was confirmed. After a lost answer to
// COMMIT the text may be saved although it returns false. The `ensures` states none of this; tests
// on PostgreSQL check it.
#[verifier::external_body]
pub async fn save_detail(crawler: &mut Crawler, product_id: &str, page: &DetailPage) -> (committed:
    bool)
    requires
        the_page_is_ready_to_save(product_id@, page.product(), page.text()),
    ensures
        // 保存は、その商品の1件だけに文章を書き、ほかの項目を変えない
        the_detail_save_was_recorded(
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
            page.text(),
            committed,
        ),
{
    unimplemented!()
}

/// The reading of one product's page.
// TRUSTED: planning stub; proven after the plan is approved.
#[verifier::external_body]
pub async fn crawl_detail(crawler: &mut Crawler, product_id: &str) -> (outcome: DetailOutcome)
    ensures
        // ページを読めないか、別の商品のページなら、何も保存しない
        // 文章が空白だけか、NUL を含むか、2万字超なら、何も保存しない
        // 保存は頼んだ商品にそのページの文章で1回だけ呼び、「成功」はコミットできたときだけ返す
        the_detail_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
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

    /// Only `ran` itself explains a history that is `ran`.
    proof fn only_these_steps(outcome: DetailOutcome, ran: Seq<DetailStep>, asked: Seq<char>)
        requires
            !the_detail_steps_of_the_outcome(outcome, ran, asked),
        ensures
            !reports(outcome, ran, asked),
    {
        assert forall|other: Seq<DetailStep>|
            Seq::<DetailStep>::empty() + ran == #[trigger] (Seq::<DetailStep>::empty() + other)
            implies !the_detail_steps_of_the_outcome(outcome, other, asked) by {
            assert(other =~= ran);
        }
    }

    /// pdd_spot: a page that was not read saves nothing and is not a success.
    #[test]
    fn spot_an_unread_page_is_not_a_success() {
        proof {
            reveal_strlit("1");
            let asked = "1"@;
            let ran = seq![DetailStep::Fetched(asked, None)];
            assert(reports(DetailOutcome::FetchFailed, ran, asked));
            assert(!the_detail_steps_of_the_outcome(DetailOutcome::Committed, ran, asked)) by {
                assert forall|text: Seq<char>| ran != #[trigger] seq![
                    DetailStep::Fetched(asked, Some((asked, text))),
                    DetailStep::Saved(asked, text, true),
                ] by {
                    assert(ran.len() == 1);
                }
            }
            only_these_steps(DetailOutcome::Committed, ran, asked);
        }
    }

    /// pdd_spot: the page of product 2 is not ready to save when product 1 was asked for.
    #[test]
    fn spot_another_products_page_is_not_saved() {
        proof {
            reveal_strlit("1");
            reveal_strlit("2");
            reveal_strlit("a");
            let (one, two, text) = ("1"@, "2"@, "a"@);
            assert(text[0] == 'a');
            assert(one[0] != two[0]);
            assert(!the_page_is_ready_to_save(one, two, text));
            assert(the_page_is_ready_to_save(one, one, text));
            let ran = seq![DetailStep::Fetched(one, Some((two, text)))];
            assert(reports(DetailOutcome::OtherProduct, ran, one));
        }
    }

    /// pdd_spot: an empty text is not ready to save, and is reported as unusable.
    #[test]
    fn spot_an_empty_text_is_unusable() {
        proof {
            reveal_strlit("1");
            let asked = "1"@;
            let empty = Seq::<char>::empty();
            assert(!the_page_is_ready_to_save(asked, asked, empty));
            let ran = seq![DetailStep::Fetched(asked, Some((asked, empty)))];
            assert(reports(DetailOutcome::Unusable, ran, asked));
        }
    }

    /// pdd_spot: a failed commit is not a success, a confirmed one is.
    #[test]
    fn spot_only_a_commit_is_a_success() {
        proof {
            reveal_strlit("1");
            reveal_strlit("a");
            let (asked, text) = ("1"@, "a"@);
            assert(text[0] == 'a');
            let failed = seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, false),
            ];
            let done = seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, true),
            ];
            assert(the_text_can_be_saved(asked, text));
            assert(failed == seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, false),
            ]);
            assert(the_detail_steps_of_the_outcome(DetailOutcome::SaveFailed, failed, asked));
            assert(reports(DetailOutcome::SaveFailed, failed, asked));
            assert(done == seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, true),
            ]);
            assert(the_detail_steps_of_the_outcome(DetailOutcome::Committed, done, asked));
            assert(reports(DetailOutcome::Committed, done, asked));
            assert(!the_detail_steps_of_the_outcome(DetailOutcome::Committed, failed, asked)) by {
                assert forall|other: Seq<char>| failed != #[trigger] seq![
                    DetailStep::Fetched(asked, Some((asked, other))),
                    DetailStep::Saved(asked, other, true),
                ] by {
                    assert(failed[1] == DetailStep::Saved(asked, text, false));
                }
            }
            only_these_steps(DetailOutcome::Committed, failed, asked);
        }
    }

    /// pdd_spot: each outcome that saves nothing, or fails to save, is told apart by the page
    /// that was read: it is neither another product's page nor one without a text to save.
    #[test]
    fn spot_an_outcome_matches_only_its_own_page() {
        proof {
            reveal_strlit("1");
            reveal_strlit("a");
            let (asked, text) = ("1"@, "a"@);
            assert(text[0] == 'a');
            let empty = Seq::<char>::empty();
            let ours = seq![DetailStep::Fetched(asked, Some((asked, text)))];
            assert(!the_detail_steps_of_the_outcome(DetailOutcome::OtherProduct, ours, asked)) by {
                assert forall|shown: Seq<char>, other: Seq<char>|
                    ours == #[trigger] seq![DetailStep::Fetched(asked, Some((shown, other)))]
                    implies shown == asked by {
                    assert(ours[0] == DetailStep::Fetched(asked, Some((shown, other))));
                }
            }
            assert(!the_detail_steps_of_the_outcome(DetailOutcome::Unusable, ours, asked)) by {
                assert forall|other: Seq<char>|
                    ours == #[trigger] seq![DetailStep::Fetched(asked, Some((asked, other)))]
                    implies the_text_can_be_saved(asked, other) by {
                    assert(ours[0] == DetailStep::Fetched(asked, Some((asked, other))));
                }
            }
            let wrote_empty = seq![
                DetailStep::Fetched(asked, Some((asked, empty))),
                DetailStep::Saved(asked, empty, false),
            ];
            assert(!the_detail_steps_of_the_outcome(
                DetailOutcome::SaveFailed,
                wrote_empty,
                asked,
            )) by {
                assert forall|other: Seq<char>|
                    wrote_empty == #[trigger] seq![
                        DetailStep::Fetched(asked, Some((asked, other))),
                        DetailStep::Saved(asked, other, false),
                    ] implies !the_text_can_be_saved(asked, other) by {
                    assert(wrote_empty[1] == DetailStep::Saved(asked, other, false));
                }
            }
        }
    }

    /// pdd_spot: every outside step is recorded with what it was given.
    #[test]
    fn spot_the_steps_are_recorded() {
        proof {
            reveal_strlit("1");
            let asked = "1"@;
            let before = Seq::<DetailStep>::empty();
            assert(the_detail_fetch_was_recorded(
                before,
                before.push(DetailStep::Fetched(asked, None)),
                asked,
                None,
            ));
            assert(the_detail_save_was_recorded(
                before,
                before.push(DetailStep::Saved(asked, asked, true)),
                asked,
                asked,
                true,
            ));
            assert forall|page: DetailPage| #[trigger] is_the_shown_id(page.product(), page) by {}
            assert forall|page: DetailPage| #[trigger] is_the_pages_text(page.text(), page) by {}
        }
    }

    /// pdd_refute: a page that was not read is not saved.
    #[cfg(pdd_refute = "unread_page_is_saved")]
    #[test]
    fn refute_unread_page_is_saved() {
        proof {
            reveal_strlit("1");
            let ran = seq![
                DetailStep::Fetched("1"@, None),
                DetailStep::Saved("1"@, "1"@, true),
            ];
            assert(reports(DetailOutcome::FetchFailed, ran, "1"@));
        }
    }

    /// pdd_refute: another product's page is not ready to save.
    #[cfg(pdd_refute = "other_products_page_is_saved")]
    #[test]
    fn refute_other_products_page_is_saved() {
        proof {
            reveal_strlit("1");
            reveal_strlit("2");
            assert(the_page_is_ready_to_save("1"@, "2"@, "1"@));
        }
    }

    /// pdd_refute: a failed commit is not a success.
    #[cfg(pdd_refute = "failed_commit_is_a_success")]
    #[test]
    fn refute_failed_commit_is_a_success() {
        proof {
            reveal_strlit("1");
            let ran = seq![
                DetailStep::Fetched("1"@, Some(("1"@, "1"@))),
                DetailStep::Saved("1"@, "1"@, false),
            ];
            assert(the_detail_steps_of_the_outcome(DetailOutcome::Committed, ran, "1"@));
        }
    }

    } // verus!
}
