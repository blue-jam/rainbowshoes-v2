//! Reads one page of a shop's listing and saves what is on it.

// The planned signature of `save_page` takes `&Vec`.
#![allow(clippy::ptr_arg)]

use anyhow::Context;
use vstd::prelude::*;

use crate::db::Db;
use crate::detail::{DetailOutcome, NextPage, choose_next_page, crawl_detail, is_a_product_id};
use crate::shops::amnibus::{self, SITE};
use crate::shops::client::{DAILY_LIMIT, INTERVAL, ShopClient};
use crate::shops::{Listing, Target, store};
// Only the specs and tests name `SiteSign`, and `cargo build` erases those.
#[allow(unused_imports)]
use rainbowshoes_domain::crawl::{Listed, SiteSign, amnibus_scope, choose_work, status_of_sign};
#[cfg(verus_only)]
use rainbowshoes_domain::crawl::{
    amnibus_scopes, offers_follow_the_ingest_rules, records_of, some_item_is_writable,
    the_only_matching_work_is_chosen, the_site_sign_decides_the_status,
};
use rainbowshoes_domain::master::{Change, MasterKey, Record, plan_changes};
#[cfg(verus_only)]
use rainbowshoes_domain::master::{is_writable, no_two_rows_share_a_key};
use rainbowshoes_domain::sale_status::SaleStatus;

verus! {

/// One outside step of a crawl and what it reported. Only the proof sees these.
pub ghost enum CrawlStep {
    /// The products read, or `None` when the page was not fetched or not readable.
    Fetched(Option<Seq<Listed>>),
    Began(bool),
    Saved(bool),
}

/// How the crawl of one page ended.
#[derive(Clone, Copy)]
pub enum CrawlOutcome {
    FetchFailed,
    NoItems,
    LoadFailed,
    NothingWritable,
    SaveFailed,
    Committed,
}

/// The job's only door to the outside world: the shop and the database.
// TRUSTED: opaque to Verus. Only the adapters below can touch what it holds.
#[verifier::external_body]
pub struct Crawler {
    pub(crate) db: Db,
    pub(crate) client: ShopClient,
    /// The requests of a day, the same count that `client` keeps.
    daily_limit: i32,
    /// The listing that the next crawl reads.
    target: Target,
    /// How many products the last page read held, and on all its pages.
    read: Option<(usize, Option<u32>)>,
}

/// One fetched page and everything read from it, prices and addresses included.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Page {
    listing: Listing,
}

/// An open database transaction, the offers and the work names it saw.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Snapshot {
    loaded: store::Loaded,
}

impl Crawler {
    /// The outside steps run so far, in order.
    pub uninterp spec fn steps(&self) -> Seq<CrawlStep>;
}

impl Page {
    /// The products listed on the page, in order.
    pub uninterp spec fn items(&self) -> Seq<Listed>;
}

impl Snapshot {
    /// The keys of the site's offers.
    pub uninterp spec fn offers(&self) -> Seq<MasterKey>;

    /// Each work's ID with each of its names and nicknames.
    pub uninterp spec fn work_names(&self) -> Seq<Record>;
}

/// The statuses to save are the ones the site's signs decide, product by product.
pub open spec fn statuses_follow_the_site_signs(
    items: Seq<Listed>,
    statuses: Seq<SaleStatus>,
) -> bool {
    &&& statuses.len() == items.len()
    &&& forall|i: int|
        0 <= i < items.len() ==> the_site_sign_decides_the_status(
            (#[trigger] items[i]).sign,
            statuses[i],
        )
}

/// The works to save are the ones the matching rule chooses, product by product.
pub open spec fn works_follow_the_matching_rule(
    items: Seq<Listed>,
    names: Seq<Record>,
    works: Seq<Option<String>>,
) -> bool {
    &&& works.len() == items.len()
    &&& forall|i: int|
        0 <= i < items.len() ==> the_only_matching_work_is_chosen(
            (#[trigger] items[i]).labels@,
            names,
            works[i],
        )
}

/// What one save may write. There is no save without a product that can be saved.
pub open spec fn what_is_saved_follows_the_rules(
    snapshot: Snapshot,
    page: Page,
    changes: Seq<Change>,
    statuses: Seq<SaleStatus>,
    works: Seq<Option<String>>,
) -> bool {
    &&& some_item_is_writable(page.items())
    &&& offers_follow_the_ingest_rules(snapshot.offers(), page.items(), changes)
    &&& statuses_follow_the_site_signs(page.items(), statuses)
    &&& works_follow_the_matching_rule(page.items(), snapshot.work_names(), works)
}

/// CRAWL-1: 取得か読み取りに失敗した場合と、保存できる商品が0件の場合は、何も保存しない。
/// 保存を呼ぶのは、保存できる商品があるときに1回だけ。「成功」はコミットできたときだけ返す。
pub open spec fn the_crawl_outcome_reports_the_steps_that_ran(
    outcome: CrawlOutcome,
    before: Seq<CrawlStep>,
    after: Seq<CrawlStep>,
) -> bool {
    exists|ran: Seq<CrawlStep>|
        {
            &&& after == #[trigger] (before + ran)
            &&& the_steps_of_the_outcome(outcome, ran)
        }
}

/// The outside steps each outcome stands for.
pub open spec fn the_steps_of_the_outcome(outcome: CrawlOutcome, ran: Seq<CrawlStep>) -> bool {
    match outcome {
        CrawlOutcome::FetchFailed => ran == seq![CrawlStep::Fetched(None)],
        CrawlOutcome::NoItems => ran == seq![CrawlStep::Fetched(Some(Seq::<Listed>::empty()))],
        CrawlOutcome::LoadFailed => exists|items: Seq<Listed>|
            items.len() > 0 && ran == #[trigger] seq![
                CrawlStep::Fetched(Some(items)),
                CrawlStep::Began(false),
            ],
        CrawlOutcome::NothingWritable => exists|items: Seq<Listed>|
            items.len() > 0 && !some_item_is_writable(items) && ran == #[trigger] seq![
                CrawlStep::Fetched(Some(items)),
                CrawlStep::Began(true),
            ],
        CrawlOutcome::SaveFailed => exists|items: Seq<Listed>|
            some_item_is_writable(items) && ran == #[trigger] seq![
                CrawlStep::Fetched(Some(items)),
                CrawlStep::Began(true),
                CrawlStep::Saved(false),
            ],
        CrawlOutcome::Committed => exists|items: Seq<Listed>|
            some_item_is_writable(items) && ran == #[trigger] seq![
                CrawlStep::Fetched(Some(items)),
                CrawlStep::Began(true),
                CrawlStep::Saved(true),
            ],
    }
}

/// The fetch was recorded with what it read.
pub open spec fn the_page_fetch_was_recorded(
    before: Seq<CrawlStep>,
    after: Seq<CrawlStep>,
    page: Option<Page>,
) -> bool {
    after == before.push(
        CrawlStep::Fetched(
            match page {
                Some(p) => Some(p.items()),
                None => None,
            },
        ),
    )
}

/// The step was recorded, saying whether a transaction was opened.
pub open spec fn the_page_load_was_recorded(
    before: Seq<CrawlStep>,
    after: Seq<CrawlStep>,
    ok: bool,
) -> bool {
    after == before.push(CrawlStep::Began(ok))
}

/// The step was recorded, saying whether the transaction was committed.
pub open spec fn the_page_save_was_recorded(
    before: Seq<CrawlStep>,
    after: Seq<CrawlStep>,
    ok: bool,
) -> bool {
    after == before.push(CrawlStep::Saved(ok))
}

/// The snapshot's offers have distinct keys.
pub open spec fn the_offers_have_distinct_keys(snapshot: Option<Snapshot>) -> bool {
    snapshot matches Some(s) ==> no_two_rows_share_a_key(s.offers())
}

/// The list is the page's products.
pub open spec fn are_the_items_of(items: Seq<Listed>, page: Page) -> bool {
    items == page.items()
}

/// The list is the snapshot's offer keys.
pub open spec fn are_the_offers_of(keys: Seq<MasterKey>, snapshot: Snapshot) -> bool {
    keys == snapshot.offers()
}

/// The list is the snapshot's work names.
pub open spec fn are_the_work_names_of(names: Seq<Record>, snapshot: Snapshot) -> bool {
    names == snapshot.work_names()
}

// TRUSTED: returns a page only when robots.txt allows the address, the shop rested at least the
// crawler's interval (30 seconds in the worker, longer if robots.txt asks), the response arrived
// and every entry of its product list was read. A missing or unreadable list, or one unreadable
// entry, gives None; a well-formed empty list gives a page with no items (shops/client.rs,
// shops/amnibus.rs). The `ensures` states none of this. Tested against a stand-in shop in
// tests/crawl.rs.
#[verifier::external_body]
pub async fn fetch_page(crawler: &mut Crawler) -> (page: Option<Page>)
    ensures
        // ページは、robots.txt が許すものだけを、30秒以上と Crawl-delay の長い方を空けて、1日の上限内で取得する
        // 403、429、確認画面が返ったら、人が再開するまで取得しない
        // 1件でも読めない商品があるページは、何も保存しない
        the_page_fetch_was_recorded(old(crawler).steps(), final(crawler).steps(), page),
{
    crawler.read = None;
    match read_listing(&mut crawler.client, &crawler.target).await {
        Ok(listing) => {
            crawler.read = Some((listing.items.len(), listing.total));
            tracing::info!(site = SITE, items = listing.items.len(), "Read a listing");
            // The new arrivals are never empty while the page is read right.
            if listing.items.is_empty() && crawler.target == Target::NewArrivals {
                tracing::error!(site = SITE, "The new arrivals hold no product");
            }
            Some(Page { listing })
        }
        Err(error) => {
            tracing::error!(site = SITE, error = %format!("{error:#}"), "Reading a listing failed");
            None
        }
    }
}

// TRUSTED: copies the products read from the page, in order, each keyed by the scope "amnibus" and
// the site's product ID. Work labels are normalized as M1 normalizes work names (shops/amnibus.rs).
// Tested in tests/crawl.rs.
#[verifier::external_body]
pub fn listed_items(page: &Page) -> (items: Vec<Listed>)
    ensures
        are_the_items_of(items@, *page),
{
    page.listing
        .items
        .iter()
        .map(|item| Listed {
            record: Record {
                key: MasterKey { scope: SITE.to_owned(), id: item.id.clone() },
                name: item.name.clone(),
            },
            sign: item.sign.clone(),
            labels: item.labels.clone(),
        })
        .collect()
}

// TRUSTED: opens one transaction, locks out other saves and reads the site's offers and the work
// names (shops/store.rs); a unique constraint on (site, site's product ID) keeps the offers' keys
// apart. Tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub async fn begin_crawl(crawler: &mut Crawler) -> (snapshot: Option<Snapshot>)
    ensures
        the_page_load_was_recorded(old(crawler).steps(), final(crawler).steps(), snapshot is Some),
        the_offers_have_distinct_keys(snapshot),
{
    match store::begin(crawler.db.pool(), SITE).await {
        Ok(loaded) => Some(Snapshot { loaded }),
        Err(error) => {
            tracing::error!(site = SITE, %error, "Loading the current offers failed");
            None
        }
    }
}

// TRUSTED: copies the snapshot's offer keys, with the scope "amnibus" and the site's product ID,
// as the listed products have them; tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub fn offer_keys(snapshot: &Snapshot) -> (keys: Vec<MasterKey>)
    ensures
        are_the_offers_of(keys@, *snapshot),
{
    snapshot.loaded.offers.clone()
}

// TRUSTED: copies the snapshot's work names; tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub fn work_names(snapshot: &Snapshot) -> (names: Vec<Record>)
    ensures
        are_the_work_names_of(names@, *snapshot),
{
    snapshot.loaded.names.clone()
}

// TRUSTED: writes the changes with their statuses, works, prices and addresses in the snapshot's
// transaction, keeps the first-registered time, keeps a known work when the new one is
// empty, deletes nothing, notes the work
// listings the page names, logs how many statuses are unknown (also when zero), and returns true
// only after the commit was confirmed; false after a lost answer to COMMIT leaves the outcome
// unknown (shops/store.rs). Tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub async fn save_page(
    crawler: &mut Crawler,
    snapshot: Snapshot,
    page: &Page,
    changes: &Vec<Change>,
    statuses: &Vec<SaleStatus>,
    works: &Vec<Option<String>>,
) -> (committed: bool)
    requires
        what_is_saved_follows_the_rules(snapshot, *page, changes@, statuses@, works@),
    ensures
        // 販売ページは商品 ID ごとに、ある行は更新してない ID だけ追加し、名前が1〜200文字で ID が空でない商品だけを書き、削除しない
        // 保存は、価格と URL を書き、初回の登録日時と、作品が空のときに付いている作品を残す
        the_page_save_was_recorded(old(crawler).steps(), final(crawler).steps(), committed),
{
    // The transaction has the connection; the crawler only records the step.
    let _ = crawler;
    match store::save(snapshot.loaded, SITE, &page.listing, changes, statuses, works).await {
        Ok(()) => {
            tracing::info!(site = SITE, "Crawl committed");
            true
        }
        Err(error) => {
            tracing::error!(site = SITE, error = %format!("{error:#}"), "Crawl commit failed");
            false
        }
    }
}

/// The records of the listed products, in order.
fn item_records(items: &Vec<Listed>) -> (records: Vec<Record>)
    ensures
        records@ == records_of(items@),
{
    let mut records: Vec<Record> = Vec::new();
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items.len(),
            records@ =~= records_of(items@).take(i as int),
        decreases items.len() - i,
    {
        let record = &items[i].record;
        records.push(
            Record {
                key: MasterKey { scope: record.key.scope.clone(), id: record.key.id.clone() },
                name: record.name.clone(),
            },
        );
        i += 1;
    }
    records
}

/// The status of each listed product.
fn item_statuses(items: &Vec<Listed>) -> (statuses: Vec<SaleStatus>)
    ensures
        statuses_follow_the_site_signs(items@, statuses@),
{
    let mut statuses: Vec<SaleStatus> = Vec::new();
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items.len(),
            statuses@.len() == i,
            forall|k: int|
                0 <= k < i ==> the_site_sign_decides_the_status(
                    (#[trigger] items@[k]).sign,
                    statuses@[k],
                ),
        decreases items.len() - i,
    {
        statuses.push(status_of_sign(&items[i].sign));
        i += 1;
    }
    statuses
}

/// The work of each listed product.
fn item_works(items: &Vec<Listed>, names: &Vec<Record>) -> (works: Vec<Option<String>>)
    ensures
        works_follow_the_matching_rule(items@, names@, works@),
{
    let mut works: Vec<Option<String>> = Vec::new();
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items.len(),
            works@.len() == i,
            forall|k: int|
                0 <= k < i ==> the_only_matching_work_is_chosen(
                    (#[trigger] items@[k]).labels@,
                    names@,
                    works@[k],
                ),
        decreases items.len() - i,
    {
        works.push(choose_work(&items[i].labels, names));
        i += 1;
    }
    works
}

/// The crawl of one page.
pub async fn crawl_page(crawler: &mut Crawler) -> (outcome: CrawlOutcome)
    ensures
        // 取得か読み取りに失敗した場合と、保存できる商品が0件の場合は、何も保存しない
        // 「成功」はコミットできたときだけ返し、結果は実行した操作と一致する
        the_crawl_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).steps(),
            final(crawler).steps(),
        ),
{
    let ghost before = crawler.steps();
    let page = match fetch_page(crawler).await {
        Some(page) => page,
        None => {
            proof {
                let ran = seq![CrawlStep::Fetched(None)];
                assert(crawler.steps() =~= before + ran);
            }
            return CrawlOutcome::FetchFailed;
        },
    };
    let items = listed_items(&page);
    if items.is_empty() {
        proof {
            assert(items@ =~= Seq::<Listed>::empty());
            let ran = seq![CrawlStep::Fetched(Some(Seq::<Listed>::empty()))];
            assert(crawler.steps() =~= before + ran);
        }
        return CrawlOutcome::NoItems;
    }
    let snapshot = match begin_crawl(crawler).await {
        Some(snapshot) => snapshot,
        None => {
            proof {
                let ran = seq![CrawlStep::Fetched(Some(items@)), CrawlStep::Began(false)];
                assert(crawler.steps() =~= before + ran);
                assert(the_steps_of_the_outcome(CrawlOutcome::LoadFailed, ran));
            }
            return CrawlOutcome::LoadFailed;
        },
    };
    let existing = offer_keys(&snapshot);
    let records = item_records(&items);
    let scopes = amnibus_scope();
    let changes = plan_changes(&existing, &records, &scopes);
    if changes.is_empty() {
        proof {
            assert forall|i: int| 0 <= i < items@.len() implies !is_writable(
                (#[trigger] items@[i]).record,
                amnibus_scopes(),
            ) by {
                assert(records@[i] == items@[i].record);
            }
            assert(!some_item_is_writable(items@));
            let ran = seq![CrawlStep::Fetched(Some(items@)), CrawlStep::Began(true)];
            assert(crawler.steps() =~= before + ran);
            assert(the_steps_of_the_outcome(CrawlOutcome::NothingWritable, ran));
        }
        return CrawlOutcome::NothingWritable;
    }
    proof {
        let first = changes@[0].item_index();
        assert(is_writable(records@[first], amnibus_scopes()));
        assert(items@[first].record == records@[first]);
        assert(some_item_is_writable(items@));
    }
    let statuses = item_statuses(&items);
    let names = work_names(&snapshot);
    let works = item_works(&items, &names);
    let committed = save_page(crawler, snapshot, &page, &changes, &statuses, &works).await;
    proof {
        let ran = seq![
            CrawlStep::Fetched(Some(items@)),
            CrawlStep::Began(true),
            CrawlStep::Saved(committed),
        ];
        assert(crawler.steps() =~= before + ran);
    }
    if committed {
        proof {
            let ran = seq![
                CrawlStep::Fetched(Some(items@)),
                CrawlStep::Began(true),
                CrawlStep::Saved(true),
            ];
            assert(the_steps_of_the_outcome(CrawlOutcome::Committed, ran));
        }
        CrawlOutcome::Committed
    } else {
        proof {
            let ran = seq![
                CrawlStep::Fetched(Some(items@)),
                CrawlStep::Began(true),
                CrawlStep::Saved(false),
            ];
            assert(the_steps_of_the_outcome(CrawlOutcome::SaveFailed, ran));
        }
        CrawlOutcome::SaveFailed
    }
}

} // verus!

/// The listing the target names, fetched and read.
async fn read_listing(client: &mut ShopClient, target: &Target) -> anyhow::Result<Listing> {
    let path = match target {
        Target::NewArrivals => "/products/list".to_owned(),
        Target::Work {
            title_ids, page, ..
        } => format!("/products/title/{title_ids}?page={page}"),
    };
    let body = client.page(&path).await?;
    let listing = match target {
        Target::NewArrivals => amnibus::new_arrivals(&body),
        Target::Work { title, page, .. } => amnibus::work_page(&body, title, *page),
    };
    match listing {
        Ok(listing) => Ok(listing),
        Err(error) => {
            client.check_challenge(&body).await?;
            Err(error)
        }
    }
}

/// How a crawler reaches the shop: tests use a stand-in and a shorter interval.
pub struct Shop {
    pub base_url: String,
    pub interval: std::time::Duration,
    pub daily_limit: i32,
}

impl Shop {
    pub fn amnibus() -> Self {
        Self {
            base_url: amnibus::BASE_URL.to_owned(),
            interval: INTERVAL,
            daily_limit: DAILY_LIMIT,
        }
    }
}

impl Crawler {
    pub fn new(db: Db, shop: Shop) -> anyhow::Result<Self> {
        let client = ShopClient::new(
            db.pool().clone(),
            SITE,
            shop.base_url,
            shop.interval,
            shop.daily_limit,
        )?;
        Ok(Self {
            db,
            client,
            daily_limit: shop.daily_limit,
            target: Target::NewArrivals,
            read: None,
        })
    }
}

/// One run: the crawl of the page `target` names, recorded in `crawl_runs` from before the request
/// to its end. An error means that the start couldn't be recorded, and nothing was fetched.
pub async fn run_crawl(crawler: &mut Crawler, target: Target) -> anyhow::Result<CrawlOutcome> {
    tracing::info!(site = SITE, ?target, "Recording the start of a crawl");
    let run = store::record_start(crawler.db.pool(), SITE, &target)
        .await
        .context("recording the start of the crawl failed")?;
    tracing::info!(site = SITE, "Recording the start of the crawl committed");
    crawler.target = target;
    let outcome = crawl_page(crawler).await;
    let (name, read) = match outcome {
        CrawlOutcome::FetchFailed => ("fetch_failed", false),
        CrawlOutcome::NoItems => ("no_items", false),
        CrawlOutcome::LoadFailed => ("load_failed", false),
        CrawlOutcome::NothingWritable => ("nothing_writable", true),
        CrawlOutcome::SaveFailed => ("save_failed", false),
        CrawlOutcome::Committed => ("committed", true),
    };
    tracing::info!(site = SITE, outcome = name, "Recording the end of a crawl");
    let recorded = store::record_finish(
        crawler.db.pool(),
        run,
        SITE,
        &crawler.target,
        name,
        crawler.read,
        (!crawler.client.deferred()).then_some(read),
    )
    .await;
    match recorded {
        Ok(()) => tracing::info!(site = SITE, "Recording the end of the crawl committed"),
        Err(error) => tracing::warn!(site = SITE, %error, "Recording the end of the crawl failed"),
    }
    Ok(outcome)
}

/// One turn of the crawl loop: reads the page that is chosen, and no other.
pub async fn crawl_next(crawler: &mut Crawler) -> anyhow::Result<()> {
    let limit = u32::try_from(crawler.daily_limit).unwrap_or(0);
    match choose_next_page(crawler, limit).await {
        // Already logged where the read failed.
        NextPage::ReadFailed | NextPage::Nothing => Ok(()),
        NextPage::NewArrivals => run_crawl(crawler, Target::NewArrivals).await.map(drop),
        NextPage::Work(target) => run_crawl(crawler, target).await.map(drop),
        NextPage::Detail(product_id) => run_detail(crawler, &product_id).await.map(drop),
    }
}

/// One reading of a product's page. The try and its day are recorded before the page is asked
/// for, once the shop can be asked: a worker that is stopped while it waits for its turn has
/// recorded nothing. They are taken back if the page is not asked for after all. An error means
/// that the database failed before the page was asked for.
pub async fn run_detail(crawler: &mut Crawler, product_id: &str) -> anyhow::Result<DetailOutcome> {
    // An ID that no page can be asked for is a try at once, without waiting for the shop.
    if is_a_product_id(product_id) && !crawler.client.ready().await? {
        return Ok(DetailOutcome::FetchFailed);
    }
    tracing::info!(
        site = SITE,
        product_id,
        "Recording a try at a product's page"
    );
    let attempt = store::record_try(crawler.db.pool(), SITE, product_id)
        .await
        .context("recording the try at the product's page failed")?;
    tracing::info!(site = SITE, product_id, "Recording the try committed");
    let outcome = crawl_detail(crawler, product_id).await;
    let name = match outcome {
        DetailOutcome::FetchFailed => "fetch_failed",
        DetailOutcome::OtherProduct => "other_product",
        DetailOutcome::Unusable => "unusable",
        DetailOutcome::SaveFailed => "save_failed",
        DetailOutcome::Committed => "committed",
    };
    tracing::info!(
        site = SITE,
        product_id,
        outcome = name,
        "Recording the end of a try"
    );
    let recorded = store::record_try_end(
        crawler.db.pool(),
        attempt,
        SITE,
        product_id,
        name,
        !crawler.client.deferred(),
    )
    .await;
    match recorded {
        Ok(()) => tracing::info!(
            site = SITE,
            product_id,
            "Recording the end of the try committed"
        ),
        Err(error) => {
            tracing::warn!(site = SITE, product_id, %error, "Recording the end of the try failed")
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod spots {
    use super::*;
    #[cfg(verus_only)]
    use rainbowshoes_domain::crawl::{a_label_names_the_work, amnibus_scopes};
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// pdd_spot: an empty page is reported as no items, never as a success.
    #[test]
    fn spot_an_empty_page_is_not_a_success() {
        proof {
            let before = Seq::<CrawlStep>::empty();
            let ran = seq![CrawlStep::Fetched(Some(Seq::<Listed>::empty()))];
            let after = before + ran;
            assert(the_crawl_outcome_reports_the_steps_that_ran(CrawlOutcome::NoItems, before, after));
            assert(!the_crawl_outcome_reports_the_steps_that_ran(CrawlOutcome::Committed, before, after)) by {
                assert forall|other: Seq<CrawlStep>| after == #[trigger] (before + other) implies
                    !the_steps_of_the_outcome(CrawlOutcome::Committed, other) by {
                    assert(other =~= ran);
                }
            }
        }
    }

    /// pdd_spot: a failed commit is not a success.
    #[test]
    fn spot_a_failed_commit_is_not_a_success() {
        proof {
            let before = Seq::<CrawlStep>::empty();
            let ran = seq![
                CrawlStep::Fetched(Some(Seq::<Listed>::empty())),
                CrawlStep::Began(true),
                CrawlStep::Saved(false),
            ];
            let after = before + ran;
            assert(!the_crawl_outcome_reports_the_steps_that_ran(CrawlOutcome::Committed, before, after)) by {
                assert forall|other: Seq<CrawlStep>| after == #[trigger] (before + other) implies
                    !the_steps_of_the_outcome(CrawlOutcome::Committed, other) by {
                    assert(other =~= ran);
                    assert(ran[2] == CrawlStep::Saved(false));
                }
            }
        }
    }

    /// The outcome is consistent with exactly these steps from an empty history.
    spec fn reports(outcome: CrawlOutcome, ran: Seq<CrawlStep>) -> bool {
        the_crawl_outcome_reports_the_steps_that_ran(
            outcome,
            Seq::<CrawlStep>::empty(),
            Seq::<CrawlStep>::empty() + ran,
        )
    }

    /// pdd_spot: each outcome stands for its own steps.
    #[test]
    fn spot_the_steps_of_each_outcome() {
        proof {
            let empty = Seq::<Listed>::empty();
            assert(reports(CrawlOutcome::FetchFailed, seq![CrawlStep::Fetched(None)]));
            assert(reports(CrawlOutcome::NoItems, seq![CrawlStep::Fetched(Some(empty))]));
            assert(!the_steps_of_the_outcome(
                CrawlOutcome::LoadFailed,
                seq![CrawlStep::Fetched(Some(empty)), CrawlStep::Began(false)],
            )) by {
                let ran = seq![CrawlStep::Fetched(Some(empty)), CrawlStep::Began(false)];
                assert forall|items: Seq<Listed>| ran == #[trigger] seq![
                    CrawlStep::Fetched(Some(items)),
                    CrawlStep::Began(false),
                ] implies items.len() == 0 by {
                    assert(ran[0] == CrawlStep::Fetched(Some(items)));
                }
            }
            assert(!some_item_is_writable(empty));
            assert(!the_steps_of_the_outcome(
                CrawlOutcome::NothingWritable,
                seq![CrawlStep::Fetched(Some(empty)), CrawlStep::Began(true)],
            )) by {
                let ran = seq![CrawlStep::Fetched(Some(empty)), CrawlStep::Began(true)];
                assert forall|items: Seq<Listed>| ran == #[trigger] seq![
                    CrawlStep::Fetched(Some(items)),
                    CrawlStep::Began(true),
                ] implies items.len() == 0 by {
                    assert(ran[0] == CrawlStep::Fetched(Some(items)));
                }
            }
            assert(!the_steps_of_the_outcome(CrawlOutcome::SaveFailed, Seq::<CrawlStep>::empty()));
            reveal_strlit("amnibus");
            reveal_strlit("1");
            assert forall|item: Listed|
                item.record.key.scope@ == "amnibus"@ && item.record.key.id@ == "1"@
                    && item.record.name@ == "1"@ implies {
                let writable = #[trigger] seq![item];
                &&& reports(
                    CrawlOutcome::LoadFailed,
                    seq![CrawlStep::Fetched(Some(writable)), CrawlStep::Began(false)],
                )
                &&& reports(
                    CrawlOutcome::SaveFailed,
                    seq![
                        CrawlStep::Fetched(Some(writable)),
                        CrawlStep::Began(true),
                        CrawlStep::Saved(false),
                    ],
                )
                &&& reports(
                    CrawlOutcome::Committed,
                    seq![
                        CrawlStep::Fetched(Some(writable)),
                        CrawlStep::Began(true),
                        CrawlStep::Saved(true),
                    ],
                )
            } by {
                let writable = seq![item];
                assert(amnibus_scopes()[0] == item.record.key.scope@);
                assert(writable[0] == item);
                assert(some_item_is_writable(writable));
            }
            assert forall|item: Listed| item.record.key.id@.len() == 0 implies reports(
                CrawlOutcome::NothingWritable,
                seq![CrawlStep::Fetched(Some(#[trigger] seq![item])), CrawlStep::Began(true)],
            ) by {
                assert(seq![item][0] == item);
                assert(!some_item_is_writable(seq![item]));
            }
        }
    }

    /// pdd_spot: a status and a work are needed for every listed product, the first included.
    #[test]
    fn spot_every_product_is_covered() {
        proof {
            assert(statuses_follow_the_site_signs(Seq::<Listed>::empty(), Seq::<SaleStatus>::empty()));
            assert(works_follow_the_matching_rule(
                Seq::<Listed>::empty(),
                Seq::<Record>::empty(),
                Seq::<Option<String>>::empty(),
            ));
            assert forall|item: Listed| #![trigger seq![item]]
                !statuses_follow_the_site_signs(seq![item], Seq::<SaleStatus>::empty())
                    && !works_follow_the_matching_rule(
                    seq![item],
                    Seq::<Record>::empty(),
                    Seq::<Option<String>>::empty(),
                ) by {}
            reveal_strlit("x");
            reveal_strlit("IN_STOCK");
            reveal_strlit("PRE_ORDER");
            reveal_strlit("PRE_RESERVATION");
            reveal_strlit("SOLD_OUT");
            reveal_strlit("RESERVATION_CLOSED");
            assert forall|item: Listed, code: String, work: String|
                item.sign == (SiteSign::Code { code, discontinued: false }) && code@ == "x"@
                    && item.labels@.len() == 0 implies {
                &&& !statuses_follow_the_site_signs(#[trigger] seq![item], seq![SaleStatus::OnSale])
                &&& !works_follow_the_matching_rule(
                    seq![item],
                    Seq::<Record>::empty(),
                    #[trigger] seq![Some(work)],
                )
            } by {
                assert(seq![item][0] == item);
                assert(!a_label_names_the_work(item.labels@, Seq::<Record>::empty(), work@));
            }
        }
    }

    /// pdd_spot: a page with no product to save can't be handed to the save.
    #[test]
    fn spot_nothing_to_save_is_not_saved() {
        proof {
            assert forall|snapshot: Snapshot, page: Page| page.items().len() == 0 implies
                !#[trigger] what_is_saved_follows_the_rules(
                snapshot,
                page,
                Seq::<Change>::empty(),
                Seq::<SaleStatus>::empty(),
                Seq::<Option<String>>::empty(),
            ) by {
                assert(!some_item_is_writable(page.items()));
            }
        }
    }

    /// pdd_spot: every outside step is recorded, and the adapters copy what they were given.
    #[test]
    fn spot_the_adapters_record_and_copy() {
        proof {
            let before = Seq::<CrawlStep>::empty();
            assert(the_page_load_was_recorded(before, before.push(CrawlStep::Began(true)), true));
            assert(the_page_save_was_recorded(before, before.push(CrawlStep::Saved(true)), true));
            assert(the_page_fetch_was_recorded(before, before.push(CrawlStep::Fetched(None)), None));
            assert forall|page: Page| #[trigger] are_the_items_of(page.items(), page) by {}
            assert forall|snapshot: Snapshot| #[trigger]
                are_the_offers_of(snapshot.offers(), snapshot) by {}
            assert forall|snapshot: Snapshot| #[trigger]
                are_the_work_names_of(snapshot.work_names(), snapshot) by {}
        }
    }

    /// pdd_refute: a fetch failure does not save.
    #[cfg(pdd_refute = "fetch_failure_saves")]
    #[test]
    fn refute_fetch_failure_saves() {
        proof {
            let before = Seq::<CrawlStep>::empty();
            let ran = seq![CrawlStep::Fetched(None), CrawlStep::Saved(true)];
            assert(the_crawl_outcome_reports_the_steps_that_ran(CrawlOutcome::FetchFailed, before, before + ran));
        }
    }

    } // verus!
}
