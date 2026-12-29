//! Brings works, characters and groups in from Wikidata and Japanese Wikipedia.

use vstd::prelude::*;

use rainbowshoes_domain::master::{Change, MasterKey, Record, plan_changes, root_scope, work_ids};
#[cfg(verus_only)]
use rainbowshoes_domain::master::{
    changes_follow_the_import_rules, no_two_rows_share_a_key, root_scopes, works_after_saving,
};

verus! {

/// Which table a record belongs to.
#[derive(Clone, Copy)]
pub enum Kind {
    Work,
    Character,
    Group,
}

/// One outside step of a run, and whether it succeeded.
#[derive(Clone, Copy)]
pub enum Step {
    Fetched(bool),
    Began(bool),
    Saved(bool),
}

/// How one run ended.
#[derive(Clone, Copy)]
pub enum ImportOutcome {
    FetchFailed,
    LoadFailed,
    SaveFailed,
    Committed,
}

/// The job's only door to the outside world: the sources and the database.
// TRUSTED: opaque to Verus. Only the adapters below can touch what it holds.
#[verifier::external_body]
pub struct Importer {
    _sources: (),
}

/// Everything one run fetched.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Batch {
    _records: (),
}

/// An open database transaction and the rows it saw.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Snapshot {
    _transaction: (),
}

impl Importer {
    /// The outside steps run so far, in order.
    pub uninterp spec fn steps(&self) -> Seq<Step>;
}

impl Batch {
    /// The fetched records of one kind, the preferred source first.
    pub uninterp spec fn records(&self, kind: Kind) -> Seq<Record>;
}

impl Snapshot {
    /// The keys of the rows of one kind.
    pub uninterp spec fn rows(&self, kind: Kind) -> Seq<MasterKey>;
}

/// 実行した外部の操作が、ちょうど `ran` の順に記録に足される。
pub open spec fn exactly_these_steps_ran(
    before: Seq<Step>,
    after: Seq<Step>,
    ran: Seq<Step>,
) -> bool {
    after =~= before + ran
}

/// The snapshot's rows of every kind have distinct keys.
pub open spec fn rows_of_every_kind_have_distinct_keys(snapshot: Option<Snapshot>) -> bool {
    snapshot matches Some(s) ==> forall|kind: Kind| no_two_rows_share_a_key(#[trigger] s.rows(kind))
}

/// The list is the snapshot's rows of that kind.
pub open spec fn is_the_rows_of(
    keys: Seq<MasterKey>,
    snapshot: Snapshot,
    kind: Kind,
) -> bool {
    keys == snapshot.rows(kind)
}

/// The list is the batch's records of that kind.
pub open spec fn is_the_records_of(records: Seq<Record>, batch: Batch, kind: Kind) -> bool {
    records == batch.records(kind)
}

/// 3種類すべての変更が、読み込んだ行と取得した項目に対する取り込みの規則に従う。
/// キャラクターと団体の所属先は、保存後に行がある作品。
pub open spec fn every_kind_follows_the_import_rules(
    snapshot: Snapshot,
    batch: Batch,
    works: Seq<Change>,
    characters: Seq<Change>,
    groups: Seq<Change>,
) -> bool {
    let parents = works_after_saving(snapshot.rows(Kind::Work), batch.records(Kind::Work), works);
    &&& changes_follow_the_import_rules(
        snapshot.rows(Kind::Work),
        batch.records(Kind::Work),
        root_scopes(),
        works,
    )
    &&& changes_follow_the_import_rules(
        snapshot.rows(Kind::Character),
        batch.records(Kind::Character),
        parents,
        characters,
    )
    &&& changes_follow_the_import_rules(
        snapshot.rows(Kind::Group),
        batch.records(Kind::Group),
        parents,
        groups,
    )
}

/// IMPORT-1: 戻り値は実行した操作と一致する。保存を呼ぶのは、取得と読み込みが成功したときに1回だけ。
/// 「成功」はコミットできたときだけ返す。
pub open spec fn the_outcome_reports_the_steps_that_ran(
    outcome: ImportOutcome,
    before: Seq<Step>,
    after: Seq<Step>,
) -> bool {
    exactly_these_steps_ran(
        before,
        after,
        match outcome {
            ImportOutcome::FetchFailed => seq![Step::Fetched(false)],
            ImportOutcome::LoadFailed => seq![Step::Fetched(true), Step::Began(false)],
            ImportOutcome::SaveFailed => seq![
                Step::Fetched(true),
                Step::Began(true),
                Step::Saved(false),
            ],
            ImportOutcome::Committed => seq![
                Step::Fetched(true),
                Step::Began(true),
                Step::Saved(true),
            ],
        },
    )
}

/// The step was recorded, saying whether a result came back.
pub open spec fn the_fetch_was_recorded(before: Seq<Step>, after: Seq<Step>, ok: bool) -> bool {
    exactly_these_steps_ran(before, after, seq![Step::Fetched(ok)])
}

/// The step was recorded, saying whether a transaction was opened.
pub open spec fn the_load_was_recorded(before: Seq<Step>, after: Seq<Step>, ok: bool) -> bool {
    exactly_these_steps_ran(before, after, seq![Step::Began(ok)])
}

/// The step was recorded, saying whether the transaction was committed.
pub open spec fn the_save_was_recorded(before: Seq<Step>, after: Seq<Step>, ok: bool) -> bool {
    exactly_these_steps_ran(before, after, seq![Step::Saved(ok)])
}

// TRUSTED: planning stub. Returns a batch only when every request and page succeeded, lists
// Wikipedia's records before Wikidata's, and picks each primary work as plans/m1-masters.md says,
// only among works that get a row. The `ensures` states none of this. Tested against stand-in
// servers and fixtures, a character listed under a manga and an anime among them.
#[verifier::external_body]
pub async fn fetch_masters(importer: &mut Importer) -> (batch: Option<Batch>)
    ensures
        the_fetch_was_recorded(old(importer).steps(), final(importer).steps(), batch is Some),
{
    unimplemented!()
}

// TRUSTED: planning stub. Opens one transaction, locks out other imports and reads the keys;
// unique constraints keep them apart. Tested on PostgreSQL.
#[verifier::external_body]
pub async fn begin_import(importer: &mut Importer) -> (snapshot: Option<Snapshot>)
    ensures
        the_load_was_recorded(old(importer).steps(), final(importer).steps(), snapshot is Some),
        rows_of_every_kind_have_distinct_keys(snapshot),
{
    unimplemented!()
}

// TRUSTED: planning stub. Lists the snapshot's keys; tested on PostgreSQL.
#[verifier::external_body]
pub fn existing_keys(snapshot: &Snapshot, kind: Kind) -> (keys: Vec<MasterKey>)
    ensures
        is_the_rows_of(keys@, *snapshot, kind),
{
    unimplemented!()
}

// TRUSTED: planning stub. Lists the batch's records; tested with fixtures.
#[verifier::external_body]
pub fn fetched_records(batch: &Batch, kind: Kind) -> (records: Vec<Record>)
    ensures
        is_the_records_of(records@, *batch, kind),
{
    unimplemented!()
}

// TRUSTED: planning stub. Writes the changes, aliases, links and memberships in the snapshot's
// transaction, deletes nothing, keeps a value when the new one is empty, and returns true only
// after the commit. Tested on PostgreSQL.
#[verifier::external_body]
pub async fn save_changes(
    importer: &mut Importer,
    snapshot: Snapshot,
    batch: &Batch,
    works: &Vec<Change>,
    characters: &Vec<Change>,
    groups: &Vec<Change>,
) -> (committed: bool)
    requires
        every_kind_follows_the_import_rules(snapshot, *batch, works@, characters@, groups@),
    ensures
        the_save_was_recorded(old(importer).steps(), final(importer).steps(), committed),
{
    unimplemented!()
}

/// One import run.
// TRUSTED: planning stub, not implemented yet. pdd-prove removes this and proves the body.
#[verifier::external_body]
pub async fn import_masters(importer: &mut Importer) -> (outcome: ImportOutcome)
    ensures
        the_outcome_reports_the_steps_that_ran(
            outcome,
            old(importer).steps(),
            final(importer).steps(),
        ),
{
    unimplemented!()
}

} // verus!
