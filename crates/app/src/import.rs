//! Brings works, characters and groups in from Wikidata and Japanese Wikipedia.

// The approved signature of `save_changes` takes `&Vec`.
#![allow(clippy::ptr_arg)]

use anyhow::Context;
use vstd::prelude::*;

use crate::db::Db;
use crate::masters::fetch::{Sources, fetch};
use crate::masters::http::PoliteClient;
use crate::masters::{Entry, Masters, store};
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
    db: Db,
    client: PoliteClient,
    sources: Sources,
    /// The row of `master_imports` for the run under way, if it is recorded.
    attempt: Option<i64>,
}

/// Everything one run fetched.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Batch {
    masters: Masters,
}

/// An open database transaction and the rows it saw.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Snapshot {
    loaded: store::Loaded,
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

// TRUSTED: returns a batch only when every query succeeded and the Wikipedia dump arrived complete
// (a listed article the dump doesn't hold is left out, and so is one that redirects to an earlier
// page of the dump that isn't read for itself, or to a section of a page), lists Wikipedia's records before Wikidata's,
// and picks each primary work as plans/m1-masters.md says, only among works that get a row
// (masters/fetch.rs, masters/dump.rs, masters/assemble.rs). The `ensures` states none of this. Tested
// against stand-in servers in tests/import.rs.
#[verifier::external_body]
pub async fn fetch_masters(importer: &mut Importer) -> (batch: Option<Batch>)
    ensures
        the_fetch_was_recorded(old(importer).steps(), final(importer).steps(), batch is Some),
{
    match fetch(&importer.client, &importer.sources).await {
        Ok(masters) => {
            tracing::info!(
                works = masters.works.len(),
                characters = masters.characters.len(),
                groups = masters.groups.len(),
                "Fetched masters"
            );
            Some(Batch { masters })
        }
        Err(error) => {
            tracing::error!(error = %format!("{error:#}"), "Fetching masters failed");
            None
        }
    }
}

// TRUSTED: opens one transaction, locks out other imports and reads the keys (masters/store.rs);
// unique constraints keep them apart. Tested on PostgreSQL in tests/import.rs.
#[verifier::external_body]
pub async fn begin_import(importer: &mut Importer) -> (snapshot: Option<Snapshot>)
    ensures
        the_load_was_recorded(old(importer).steps(), final(importer).steps(), snapshot is Some),
        rows_of_every_kind_have_distinct_keys(snapshot),
{
    match store::begin(importer.db.pool()).await {
        Ok(loaded) => Some(Snapshot { loaded }),
        Err(error) => {
            tracing::error!(%error, "Loading the current masters failed");
            None
        }
    }
}

// TRUSTED: copies the snapshot's keys; tested on PostgreSQL in tests/import.rs.
#[verifier::external_body]
pub fn existing_keys(snapshot: &Snapshot, kind: Kind) -> (keys: Vec<MasterKey>)
    ensures
        is_the_rows_of(keys@, *snapshot, kind),
{
    match kind {
        Kind::Work => snapshot.loaded.works.clone(),
        Kind::Character => snapshot.loaded.characters.clone(),
        Kind::Group => snapshot.loaded.groups.clone(),
    }
}

// TRUSTED: copies the batch's records in order; tested with stand-in servers in tests/import.rs.
#[verifier::external_body]
pub fn fetched_records(batch: &Batch, kind: Kind) -> (records: Vec<Record>)
    ensures
        is_the_records_of(records@, *batch, kind),
{
    let entries = match kind {
        Kind::Work => &batch.masters.works,
        Kind::Character => &batch.masters.characters,
        Kind::Group => &batch.masters.groups,
    };
    entries.iter().map(Entry::record).collect()
}

// TRUSTED: writes the changes, aliases, links, relations and memberships in the snapshot's
// transaction, marks a recorded run as committed in it,
// deletes nothing, keeps a value when the new one is empty, and returns true only after the commit
// was confirmed; false after a lost answer to COMMIT leaves the outcome unknown (masters/store.rs). Tested on PostgreSQL in tests/import.rs.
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
    // The transaction has the connection; the importer only says which run this is.
    let attempt = importer.attempt;
    match store::save(snapshot.loaded, &batch.masters, works, characters, groups, attempt).await {
        Ok(()) => {
            tracing::info!("Master import committed");
            true
        }
        Err(error) => {
            tracing::error!(error = %format!("{error:#}"), "Master import failed");
            false
        }
    }
}

/// One import run.
pub async fn import_masters(importer: &mut Importer) -> (outcome: ImportOutcome)
    ensures
        the_outcome_reports_the_steps_that_ran(
            outcome,
            old(importer).steps(),
            final(importer).steps(),
        ),
{
    let batch = match fetch_masters(importer).await {
        Some(batch) => batch,
        None => return ImportOutcome::FetchFailed,
    };
    let snapshot = match begin_import(importer).await {
        Some(snapshot) => snapshot,
        None => return ImportOutcome::LoadFailed,
    };
    let existing_works = existing_keys(&snapshot, Kind::Work);
    let fetched_works = fetched_records(&batch, Kind::Work);
    let scopes = root_scope();
    let works = plan_changes(&existing_works, &fetched_works, &scopes);
    let parents = work_ids(&existing_works, &fetched_works, &works);
    let characters = plan_changes(
        &existing_keys(&snapshot, Kind::Character),
        &fetched_records(&batch, Kind::Character),
        &parents,
    );
    let groups = plan_changes(
        &existing_keys(&snapshot, Kind::Group),
        &fetched_records(&batch, Kind::Group),
        &parents,
    );
    if save_changes(importer, snapshot, &batch, &works, &characters, &groups).await {
        ImportOutcome::Committed
    } else {
        ImportOutcome::SaveFailed
    }
}

} // verus!

impl Importer {
    /// `pause` is the rest after each request to a source.
    pub fn new(db: Db, sources: Sources, pause: std::time::Duration) -> anyhow::Result<Self> {
        Ok(Self {
            db,
            client: PoliteClient::new(pause)?,
            sources,
            attempt: None,
        })
    }
}

/// One import run, recorded in `master_imports` from before the download to its end. An error
/// means that the start couldn't be recorded, and nothing was fetched.
pub async fn run_import(importer: &mut Importer) -> anyhow::Result<ImportOutcome> {
    tracing::info!("Recording the start of an import");
    let attempt = store::record_start(importer.db.pool())
        .await
        .context("recording the start of the import failed")?;
    tracing::info!("Recording the start of the import committed");
    importer.attempt = Some(attempt);
    let outcome = import_masters(importer).await;
    // A commit marks the run itself, in its own transaction.
    if !matches!(outcome, ImportOutcome::Committed) {
        tracing::info!("Recording a failed import");
        match store::record_failure(importer.db.pool(), attempt).await {
            Ok(()) => tracing::info!("Recording the failed import committed"),
            // The row stays unfinished, which counts as a failure too.
            Err(error) => tracing::warn!(%error, "Recording the failed import failed"),
        }
    }
    Ok(outcome)
}
