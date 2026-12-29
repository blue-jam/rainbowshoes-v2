//! Reads one page of a shop's listing and saves what is on it.

// The planned signature of `save_page` takes `&Vec`.
#![allow(clippy::ptr_arg)]
// Planning stubs don't read their arguments or call what they will. Remove when implementing.
#![allow(unused_variables, unused_imports)]

use vstd::prelude::*;

use rainbowshoes_domain::crawl::{Listed, SiteSign, amnibus_scope, choose_work, status_of_sign};
#[cfg(verus_only)]
use rainbowshoes_domain::crawl::{
    offers_follow_the_ingest_rules, records_of, some_item_is_writable,
    the_only_matching_work_is_chosen, the_site_sign_decides_the_status,
};
#[cfg(verus_only)]
use rainbowshoes_domain::master::no_two_rows_share_a_key;
use rainbowshoes_domain::master::{Change, MasterKey, Record, plan_changes};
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
pub struct Crawler {}

/// One fetched page and everything read from it, prices and addresses included.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Page {}

/// An open database transaction, the offers and the work names it saw.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Snapshot {}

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

// TRUSTED: planning stub. To be: returns a page only when robots.txt allows the address, the host
// rested at least 30 seconds (longer if robots.txt asks), the response arrived and every entry of
// its product list was read. A missing or unreadable list, or one unreadable entry, gives None; a
// well-formed empty list gives a page with no items.
#[verifier::external_body]
pub async fn fetch_page(crawler: &mut Crawler) -> (page: Option<Page>)
    ensures
        the_page_fetch_was_recorded(old(crawler).steps(), final(crawler).steps(), page),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: copies the products read from the page, in order, each keyed by
// the scope "amnibus" and the site's product ID. Work labels are normalized as M1 normalizes work
// names (masters/mod.rs).
#[verifier::external_body]
pub fn listed_items(page: &Page) -> (items: Vec<Listed>)
    ensures
        are_the_items_of(items@, *page),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: opens one transaction and reads the site's offers and the work
// names; a unique constraint on (site, site's product ID) keeps the offers' keys apart. The URL is
// made from that ID.
#[verifier::external_body]
pub async fn begin_crawl(crawler: &mut Crawler) -> (snapshot: Option<Snapshot>)
    ensures
        the_page_load_was_recorded(old(crawler).steps(), final(crawler).steps(), snapshot is Some),
        the_offers_have_distinct_keys(snapshot),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: copies the snapshot's offer keys, with the scope "amnibus" and the
// site's product ID, as the listed products have them.
#[verifier::external_body]
pub fn offer_keys(snapshot: &Snapshot) -> (keys: Vec<MasterKey>)
    ensures
        are_the_offers_of(keys@, *snapshot),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: copies the snapshot's work names.
#[verifier::external_body]
pub fn work_names(snapshot: &Snapshot) -> (names: Vec<Record>)
    ensures
        are_the_work_names_of(names@, *snapshot),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: writes the changes with their statuses, works, prices and
// addresses in the snapshot's transaction, keeps the first-registered time, keeps a known work when the new one is empty,
// deletes nothing, logs how many statuses are unknown (also when zero), and returns true only after
// the commit was confirmed; false after a lost answer to COMMIT leaves the outcome unknown.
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
        the_page_save_was_recorded(old(crawler).steps(), final(crawler).steps(), committed),
{
    unimplemented!()
}

/// The crawl of one page.
// TRUSTED: planning stub; proven after the plan is approved.
#[verifier::external_body]
pub async fn crawl_page(crawler: &mut Crawler) -> (outcome: CrawlOutcome)
    ensures
        the_crawl_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).steps(),
            final(crawler).steps(),
        ),
{
    unimplemented!()
}

} // verus!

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
