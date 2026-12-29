//! Brings works, characters and groups in from Wikidata and Japanese Wikipedia.

use vstd::prelude::*;

use rainbowshoes_domain::master::{Change, MasterKey, plan_changes};
#[cfg(verus_only)]
use rainbowshoes_domain::master::{changes_follow_the_import_rules, no_two_rows_share_a_key};

use crate::db::Db;

verus! {

/// Which table a key belongs to.
#[derive(Clone, Copy)]
pub enum Kind {
    Work,
    Character,
    Group,
}

/// Everything one run fetched. It exists only when every request and every page succeeded.
// TRUSTED: opaque to Verus; only the adapters below read it.
#[verifier::external_body]
pub struct Batch {
    records: (),
}

impl Batch {
    /// The keys of the fetched records of one kind.
    pub uninterp spec fn keys(&self, kind: Kind) -> Seq<MasterKey>;
}

/// How one run ended.
pub enum ImportOutcome {
    FetchFailed,
    LoadFailed,
    SaveFailed,
    Committed,
}

// TRUSTED: planning stub. Returns a batch only when the whole fetch succeeded; tested against
// stand-in servers.
#[verifier::external_body]
pub async fn fetch_masters() -> Option<Batch> {
    unimplemented!()
}

// TRUSTED: planning stub. Lists the keys of the records in the batch; tested with fixtures.
#[verifier::external_body]
pub fn fetched_keys(batch: &Batch, kind: Kind) -> (keys: Vec<MasterKey>)
    ensures
        keys@ == batch.keys(kind),
{
    unimplemented!()
}

// TRUSTED: planning stub. Unique constraints keep the keys of the rows apart; tested on PostgreSQL.
#[verifier::external_body]
pub async fn load_keys(db: &Db, kind: Kind) -> (rows: Option<Vec<MasterKey>>)
    ensures
        rows matches Some(rows) ==> no_two_rows_share_a_key(rows@),
{
    unimplemented!()
}

// TRUSTED: planning stub. Writes all the changes in one transaction and deletes nothing; returns
// true only after the commit. Tested on PostgreSQL.
#[verifier::external_body]
pub async fn save_changes(
    db: &Db,
    batch: &Batch,
    works: (&Vec<MasterKey>, &Vec<Change>),
    characters: (&Vec<MasterKey>, &Vec<Change>),
    groups: (&Vec<MasterKey>, &Vec<Change>),
) -> bool
    requires
        changes_follow_the_import_rules(works.0@, batch.keys(Kind::Work), works.1@),
        changes_follow_the_import_rules(characters.0@, batch.keys(Kind::Character), characters.1@),
        changes_follow_the_import_rules(groups.0@, batch.keys(Kind::Group), groups.1@),
{
    unimplemented!()
}

/// One import run. The only write is `save_changes`, which takes a whole `Batch` and demands
/// changes that follow the import rules.
// TRUSTED: planning stub, not implemented yet. pdd-prove removes this and proves the body.
#[verifier::external_body]
pub async fn import_masters(db: &Db) -> ImportOutcome {
    unimplemented!()
}

} // verus!
