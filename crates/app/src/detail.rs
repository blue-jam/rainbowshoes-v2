//! Reads one product's own page on a shop and saves what it says about the product.

use vstd::prelude::*;

use crate::crawl::Crawler;
use crate::shops::amnibus::{self, SITE};
use crate::shops::client::ShopClient;
use crate::shops::{Target, store};
use rainbowshoes_domain::detail::can_save_text;
use rainbowshoes_domain::detail::{NextRead, ShopDay, next_read};
#[cfg(verus_only)]
use rainbowshoes_domain::detail::{the_next_read_of, the_text_can_be_saved};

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

// TRUSTED: asks for the page of this product only when the ID is digits, robots.txt allows the
// address, the shop's interval (30 seconds, or a longer Crawl-delay) has passed and the day's limit
// allows; asks for no image, follows no redirect and does not retry. A 404 or another failed answer
// makes the shop wait; a refusal, or an unreadable page that asks for a person, stops the crawl. It
// returns a page only when the response arrived, the page names its product's digits in `og:url`
// and holds the block of the description. The text is that whole block but the company's, with the
// notes, one line to each block element (shops/amnibus.rs). On `None` the client's `deferred` is
// true when the reading ended before the page itself was asked for (robots.txt could not be read,
// no turn could be claimed, the day's limit or a stop). It is false for a path robots.txt forbids
// and for an ID that is not digits, whatever it was before, so those count as tries. The `ensures`
// states none of this; tests against a stand-in shop check it (tests/detail.rs).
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
    match read_product(&mut crawler.client, product_id).await {
        Ok(detail) => {
            tracing::info!(
                site = SITE,
                product_id,
                characters = detail.text.chars().count(),
                "Read a product's page"
            );
            Some(DetailPage { product_id: detail.product_id, text: detail.text })
        }
        Err(error) => {
            tracing::error!(
                site = SITE,
                product_id,
                error = %format!("{error:#}"),
                "Reading a product's page failed"
            );
            None
        }
    }
}

// TRUSTED: copies the ID the page shows.
#[verifier::external_body]
pub fn shown_id(page: &DetailPage) -> (id: String)
    ensures
        // ページが表示している商品 ID をそのまま返す
        is_the_shown_id(id@, *page),
{
    page.product_id.clone()
}

// TRUSTED: copies the page's text.
#[verifier::external_body]
pub fn page_text(page: &DetailPage) -> (text: String)
    ensures
        // ページの文章をそのまま返す
        is_the_pages_text(text@, *page),
{
    page.text.clone()
}

// TRUSTED: writes the page's text to the one `amnibus` offer of this product that has no text yet,
// and changes no other column (shops/store.rs). The caller records the try and its day before the
// fetch, sets the day again after a page that was asked for (a turn may come after midnight), and
// takes both back when `deferred` (crawl.rs, `run_detail`). It returns true only when exactly that
// row was written and the commit was confirmed. After a lost answer to COMMIT the text may be saved
// although it returns false. The `ensures` states none of this; tests on PostgreSQL check it
// (tests/detail.rs).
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
    tracing::info!(site = SITE, product_id, "Saving a product's text");
    match store::save_detail(crawler.db.pool(), SITE, product_id, &page.text).await {
        Ok(true) => {
            tracing::info!(site = SITE, product_id, "Saving a product's text committed");
            true
        }
        Ok(false) => {
            tracing::warn!(site = SITE, product_id, "No offer was waiting for the text");
            false
        }
        Err(error) => {
            tracing::error!(site = SITE, product_id, %error, "Saving a product's text failed");
            false
        }
    }
}

/// The reading of one product's page.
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
    let ghost before = crawler.detail_steps();
    let ghost asked = product_id@;
    let page = match fetch_detail(crawler, product_id).await {
        Some(page) => page,
        None => {
            proof {
                let ran = seq![DetailStep::Fetched(asked, None)];
                assert(crawler.detail_steps() =~= before + ran);
            }
            return DetailOutcome::FetchFailed;
        },
    };
    let shown = shown_id(&page);
    let text = page_text(&page);
    let ghost read = DetailStep::Fetched(asked, Some((shown@, text@)));
    if shown.as_str() != product_id {
        proof {
            let ran = seq![read];
            assert(crawler.detail_steps() =~= before + ran);
            assert(the_detail_steps_of_the_outcome(DetailOutcome::OtherProduct, ran, asked));
        }
        return DetailOutcome::OtherProduct;
    }
    if !can_save_text(product_id, text.as_str()) {
        proof {
            let ran = seq![read];
            assert(crawler.detail_steps() =~= before + ran);
            assert(the_detail_steps_of_the_outcome(DetailOutcome::Unusable, ran, asked));
        }
        return DetailOutcome::Unusable;
    }
    let committed = save_detail(crawler, product_id, &page).await;
    let outcome = if committed {
        DetailOutcome::Committed
    } else {
        DetailOutcome::SaveFailed
    };
    proof {
        let ran = seq![read, DetailStep::Saved(asked, text@, committed)];
        assert(crawler.detail_steps() =~= before + ran);
        assert(the_detail_steps_of_the_outcome(outcome, ran, asked));
    }
    outcome
}

/// What waits to be read, as the shop's records say.
pub struct Waiting {
    pub day: ShopDay,
    /// The product whose page is next, if any waits.
    pub detail: Option<String>,
    /// The listing of a work that is next, if any is due.
    pub work: Option<Target>,
}

/// The page to read now.
pub enum NextPage {
    ReadFailed,
    Nothing,
    NewArrivals,
    Detail(String),
    Work(Target),
}

impl Crawler {
    /// What each choice of a page read from the records, in order. `None` when the read failed.
    pub uninterp spec fn choice_reads(&self) -> Seq<Option<Waiting>>;
}

/// A work's listing waits. The new arrivals named as a work's listing don't count.
pub open spec fn a_works_listing_waits(work: Option<Target>) -> bool {
    work is Some && work->0 is Work
}

/// The page chosen is the one the priority picks from what was read.
pub open spec fn the_page_chosen_follows(
    read: Option<Waiting>,
    limit: u32,
    next: NextPage,
) -> bool {
    match read {
        None => next == NextPage::ReadFailed,
        Some(waiting) => next == match the_next_read_of(
            waiting.day,
            limit,
            waiting.detail is Some,
            a_works_listing_waits(waiting.work),
        ) {
            NextRead::NewArrivals => NextPage::NewArrivals,
            NextRead::Detail => NextPage::Detail(waiting.detail->0),
            NextRead::Work => NextPage::Work(waiting.work->0),
            NextRead::Nothing => NextPage::Nothing,
        },
    }
}

/// The read was recorded with what it returned.
pub open spec fn the_records_were_read(
    before: Seq<Option<Waiting>>,
    after: Seq<Option<Waiting>>,
    read: Option<Waiting>,
) -> bool {
    after == before.push(read)
}

/// CRAWL-4: 記録を1回読み、読めた内容から優先順で次のページを選ぶ。読めなければ何も選ばない。
pub open spec fn the_choice_follows_the_records(
    before: Seq<Option<Waiting>>,
    after: Seq<Option<Waiting>>,
    limit: u32,
    next: NextPage,
) -> bool {
    exists|read: Option<Waiting>|
        {
            &&& after == #[trigger] before.push(read)
            &&& the_page_chosen_follows(read, limit, next)
        }
}

// TRUSTED: reads whether the shop is stopped, today's requests and hour (JST), whether the new
// arrivals are due (no run of the new arrivals started within the hour, whatever its outcome; runs
// that read a product's page don't count), the product to read (no saved text, fewer than 5 tries,
// not tried today; untried ones first, then the newest), and the work's listing that is due (one
// under way first, then one not visited for 24 hours, the one visited longest ago first)
// (shops/store.rs). `None` when a query fails. The `ensures` states none of this; tests on
// PostgreSQL check it (tests/crawl.rs, tests/detail.rs).
#[verifier::external_body]
pub async fn read_waiting(crawler: &mut Crawler) -> (read: Option<Waiting>)
    ensures
        // 待っているページは、停止、今日の回数、新着の時刻、未保存の商品、作品の巡回の記録から読む
        the_records_were_read(old(crawler).choice_reads(), final(crawler).choice_reads(), read),
{
    match store::waiting(crawler.db.pool(), SITE).await {
        Ok(waiting) => Some(waiting),
        Err(error) => {
            tracing::error!(site = SITE, %error, "Reading what waits to be read failed");
            None
        }
    }
}

/// The choice of the page to read now. The crawl loop reads no page that this did not name.
pub async fn choose_next_page(crawler: &mut Crawler, limit: u32) -> (next: NextPage)
    ensures
        // 記録を1回読み、停止と上限を守り、新着、詳細、作品の順で選び、読めなければ何も選ばない
        the_choice_follows_the_records(
            old(crawler).choice_reads(),
            final(crawler).choice_reads(),
            limit,
            next,
        ),
{
    let ghost before = crawler.choice_reads();
    let read = read_waiting(crawler).await;
    let ghost seen = read;
    let next = match read {
        None => NextPage::ReadFailed,
        Some(waiting) => {
            let day = waiting.day;
            let detail = waiting.detail;
            let work = waiting.work;
            let work_waits = matches!(work, Some(Target::Work { .. }));
            match next_read(day, limit, detail.is_some(), work_waits) {
                NextRead::NewArrivals => NextPage::NewArrivals,
                NextRead::Detail => NextPage::Detail(detail.unwrap()),
                NextRead::Work => NextPage::Work(work.unwrap()),
                NextRead::Nothing => NextPage::Nothing,
            }
        },
    };
    assert(the_page_chosen_follows(seen, limit, next));
    assert(crawler.choice_reads() == before.push(seen));
    next
}

} // verus!

/// Whether the shop's ID of a product is digits, as the address of its page takes it.
pub(crate) fn is_a_product_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
}

/// The product's page, fetched and read.
async fn read_product(
    client: &mut ShopClient,
    product_id: &str,
) -> anyhow::Result<amnibus::Detail> {
    if !is_a_product_id(product_id) {
        client.give_up();
        anyhow::bail!("the ID is not made of digits: {product_id:?}");
    }
    let body = client
        .page(&format!("/products/detail/{product_id}"))
        .await?;
    match amnibus::product_page(&body) {
        Ok(detail) => Ok(detail),
        Err(error) => {
            client.check_challenge(&body).await?;
            Err(error)
        }
    }
}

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
            let wrote_empty_and_committed = seq![
                DetailStep::Fetched(asked, Some((asked, empty))),
                DetailStep::Saved(asked, empty, true),
            ];
            assert(!the_detail_steps_of_the_outcome(
                DetailOutcome::Committed,
                wrote_empty_and_committed,
                asked,
            )) by {
                assert forall|other: Seq<char>|
                    wrote_empty_and_committed == #[trigger] seq![
                        DetailStep::Fetched(asked, Some((asked, other))),
                        DetailStep::Saved(asked, other, true),
                    ] implies !the_text_can_be_saved(asked, other) by {
                    assert(wrote_empty_and_committed[1] == DetailStep::Saved(asked, other, true));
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

    spec fn a_work(title_ids: String, title: String, page: u32) -> Target {
        Target::Work { title_ids, title, page }
    }

    spec fn reading(day: ShopDay, detail: Option<String>, work: Option<Target>) -> Option<Waiting> {
        Some(Waiting { day, detail, work })
    }

    /// pdd_spot: the page chosen is the one that was read to be waiting.
    #[test]
    fn spot_the_chosen_page_is_the_waiting_one() {
        proof {
            let day = ShopDay { stopped: false, requests: 0, hour: 0, arrivals_due: false };
            assert forall|id: String, work: Option<Target>| true implies {
                let read = #[trigger] reading(day, Some(id), work);
                &&& the_page_chosen_follows(read, 1000, NextPage::Detail(id))
                &&& !the_page_chosen_follows(read, 1000, NextPage::Nothing)
                &&& !the_page_chosen_follows(read, 1000, NextPage::NewArrivals)
            } by {}
            assert forall|title_ids: String, title: String, page: u32| true implies {
                &&& the_page_chosen_follows(
                    #[trigger] reading(day, None, Some(a_work(title_ids, title, page))),
                    1000,
                    NextPage::Work(a_work(title_ids, title, page)),
                )
                &&& !the_page_chosen_follows(
                    reading(day, None, Some(a_work(title_ids, title, page))),
                    1000,
                    NextPage::Nothing,
                )
            } by {}
            let no_work = reading(day, None, Some(Target::NewArrivals));
            assert(the_page_chosen_follows(no_work, 1000, NextPage::Nothing));
            assert(!the_page_chosen_follows(no_work, 1000, NextPage::Work(Target::NewArrivals)));
            let due = ShopDay { arrivals_due: true, ..day };
            let read = Some(Waiting { day: due, detail: None, work: None });
            assert(the_page_chosen_follows(read, 1000, NextPage::NewArrivals));
            let idle = Some(Waiting { day, detail: None, work: None });
            assert(the_page_chosen_follows(idle, 1000, NextPage::Nothing));
            let stopped = ShopDay { stopped: true, ..due };
            assert forall|id: String| true implies {
                &&& the_page_chosen_follows(
                    #[trigger] reading(stopped, Some(id), None),
                    1000,
                    NextPage::Nothing,
                )
                &&& the_page_chosen_follows(reading(due, Some(id), None), 0, NextPage::Nothing)
            } by {}
            assert(the_page_chosen_follows(None, 1000, NextPage::ReadFailed));
            assert(!the_page_chosen_follows(None, 1000, NextPage::NewArrivals));
        }
    }

    /// pdd_spot: the choice reads the records once and reports what follows from them.
    #[test]
    fn spot_the_choice_follows_one_reading() {
        proof {
            let before = Seq::<Option<Waiting>>::empty();
            let after = before.push(None);
            assert(the_records_were_read(before, after, None));
            assert(the_choice_follows_the_records(before, after, 1000, NextPage::ReadFailed));
            assert(!the_choice_follows_the_records(before, before, 1000, NextPage::ReadFailed)) by {
                assert forall|read: Option<Waiting>| before != #[trigger] before.push(read) by {
                    assert(before.push(read).len() == 1);
                }
            }
        }
    }

    /// pdd_refute: nothing is chosen when the records can't be read.
    #[cfg(pdd_refute = "a_page_is_chosen_unread")]
    #[test]
    fn refute_a_page_is_chosen_unread() {
        proof {
            assert(the_page_chosen_follows(None, 1000, NextPage::NewArrivals));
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
