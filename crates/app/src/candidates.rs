//! Makes the candidates of one product (plans/m3-candidates.md).

// The planned signatures take `&Vec`.
#![allow(clippy::ptr_arg)]
// The stubs read no argument and nothing calls them yet. Removed with the stubs.
#![allow(unused_variables, dead_code)]

use vstd::prelude::*;

use crate::db::Db;
use rainbowshoes_domain::candidate::{
    Candidate, CandidateChange, Hit, Member, Span, StoredCandidate,
};
#[cfg(verus_only)]
use rainbowshoes_domain::candidate::{
    candidates_follow_the_rules, changes_follow_the_candidate_rules, every_span_is_in_order,
    no_two_stored_rows_share_a_pair,
};

verus! {

/// What one product's candidates are made from.
pub struct Material {
    /// `products.work_id` is set.
    pub has_work: bool,
    /// What the candidates are made from: the product's name, text and work, the latest
    /// successful master import and the version of the rules, as they were when read.
    pub made_from: String,
    pub hits: Vec<Hit>,
    /// Where the names and nicknames of the works in the scope occur. Empty without a work.
    pub work_names: Vec<Span>,
    pub members: Vec<Member>,
    /// The candidates saved before.
    pub stored: Vec<StoredCandidate>,
}

/// One outside step of the job. Only the proof sees these.
pub ghost enum CandidateStep {
    /// The product asked for, and what was read. `None` when it could not be read.
    Loaded(Seq<char>, Option<Material>),
    /// The product written to, what was read for it, the candidates, the writes, and whether they
    /// were committed.
    Saved(Seq<char>, Material, Seq<Candidate>, Seq<CandidateChange>, bool),
}

/// How the making of one product's candidates ended.
#[verifier::external_derive]
#[derive(Clone, Copy)]
pub enum GenerateOutcome {
    LoadFailed,
    SaveFailed,
    Committed,
}

/// The job's only door to the outside world: the database and the name search.
// TRUSTED: opaque to Verus. Only the adapters below can touch what it holds.
#[verifier::external_body]
pub struct Generator {
    pub(crate) db: Db,
}

impl Generator {
    /// The outside steps run so far, in order.
    pub uninterp spec fn steps(&self) -> Seq<CandidateStep>;
}

/// What the adapter promises about what it read.
pub open spec fn the_material_is_well_formed(material: Option<Material>) -> bool {
    match material {
        Some(m) => every_span_is_in_order(m.hits@, m.work_names@)
            && no_two_stored_rows_share_a_pair(m.stored@),
        None => true,
    }
}

/// The load was recorded with the product asked for and what was read.
pub open spec fn the_material_load_was_recorded(
    before: Seq<CandidateStep>,
    after: Seq<CandidateStep>,
    product: Seq<char>,
    material: Option<Material>,
) -> bool {
    after == before.push(CandidateStep::Loaded(product, material))
}

/// The save was recorded with what it wrote and whether it was committed.
pub open spec fn the_candidate_save_was_recorded(
    before: Seq<CandidateStep>,
    after: Seq<CandidateStep>,
    product: Seq<char>,
    material: Material,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
    committed: bool,
) -> bool {
    after == before.push(CandidateStep::Saved(product, material, found, changes, committed))
}

/// What one save may write: the candidates the rules choose from what was read, and the writes
/// that bring the saved rows up to them.
pub open spec fn what_is_saved_follows_the_candidate_rules(
    material: Material,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    &&& candidates_follow_the_rules(
        material.hits@,
        material.work_names@,
        material.members@,
        material.has_work,
        found,
    )
    &&& changes_follow_the_candidate_rules(material.stored@, found, changes)
}

/// The outside steps each outcome stands for.
pub open spec fn the_generate_steps_of_the_outcome(
    outcome: GenerateOutcome,
    ran: Seq<CandidateStep>,
    product: Seq<char>,
) -> bool {
    match outcome {
        GenerateOutcome::LoadFailed => ran == seq![CandidateStep::Loaded(product, None)],
        GenerateOutcome::SaveFailed => saved_what_the_rules_allow(ran, product, false),
        GenerateOutcome::Committed => saved_what_the_rules_allow(ran, product, true),
    }
}

/// One load, then one save of what the rules allow, ending as `committed` says.
pub open spec fn saved_what_the_rules_allow(
    ran: Seq<CandidateStep>,
    product: Seq<char>,
    committed: bool,
) -> bool {
    exists|material: Material, found: Seq<Candidate>, changes: Seq<CandidateChange>|
        what_is_saved_follows_the_candidate_rules(material, found, changes) && ran
            == #[trigger] seq![
            CandidateStep::Loaded(product, Some(material)),
            CandidateStep::Saved(product, material, found, changes, committed),
        ]
}

/// CAND-6: 戻り値は実行した操作と一致し、「成功」はコミットできたときだけ返す。
pub open spec fn the_generate_outcome_reports_the_steps_that_ran(
    outcome: GenerateOutcome,
    before: Seq<CandidateStep>,
    after: Seq<CandidateStep>,
    product: Seq<char>,
) -> bool {
    exists|ran: Seq<CandidateStep>|
        {
            &&& after == #[trigger] (before + ran)
            &&& the_generate_steps_of_the_outcome(outcome, ran, product)
        }
}

// TRUSTED: planning stub. To be, all from one snapshot of the database:
// - The scope of a product with a work: that work and the works related to it (one step of
//   `work_relations`). Characters whose primary work, or a row of `character_works`, is in the
//   scope; the groups of those works; every `group_members` row of those groups. Names looked for:
//   full names, aliases, given names, family names and group names. `work_names` holds every place
//   the name or a nickname of a work in the scope occurs.
// - Without a work: the full name of every character, nothing else; `work_names` and `members` are
//   empty.
// - The product's name and text, line by line. Names and lines are normalized alike (NFKC, white
//   space removed, lower case); a match never crosses lines. Every occurrence is reported,
//   overlaps included, with the registered name, its kind and its character or group, and
//   `on_boundary` and `latin` as `Hit` defines them.
// - `stored`: every saved candidate of the product. `made_from`: what was read.
// The `ensures` states none of this; tests on PostgreSQL and on fixed texts check it, with a
// Latin name right next to kana among them.
#[verifier::external_body]
pub async fn load_material(generator: &mut Generator, product_id: &str) -> (material: Option<
    Material,
>)
    ensures
        // 読み込みは、頼んだ商品と読んだ内容を記録する
        the_material_load_was_recorded(
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
            material,
        ),
        // Note: the spans are in order and the saved rows hold each pair once.
        the_material_is_well_formed(material),
{
    unimplemented!()
}

// TRUSTED: planning stub. To be: in one transaction, writes the changes of this product, each with
// the term, kind and field of `material.hits[found[..].hit]`, and records `material.made_from` as it
// is, reading nothing again. It never writes the judgement columns. An insert whose pair got a row
// meanwhile does nothing, and updates and deletes touch only rows that still have no judgement, so
// what a person decides between the load and the save stays. It returns true only when the commit
// was confirmed. The `ensures` states none of this; tests on PostgreSQL check it.
#[verifier::external_body]
pub async fn save_candidates(
    generator: &mut Generator,
    product_id: &str,
    material: &Material,
    found: &Vec<Candidate>,
    changes: &Vec<CandidateChange>,
) -> (committed: bool)
    requires
        // Only what the rules choose is saved.
        what_is_saved_follows_the_candidate_rules(*material, found@, changes@),
    ensures
        // 保存は、渡した候補と変更を、その商品について記録する
        the_candidate_save_was_recorded(
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
            *material,
            found@,
            changes@,
            committed,
        ),
{
    unimplemented!()
}

/// Makes the candidates of one product and saves them.
// TRUSTED: planning stub. The body is written and proven after the spec is approved.
#[verifier::external_body]
pub async fn generate_candidates(generator: &mut Generator, product_id: &str) -> (outcome:
    GenerateOutcome)
    ensures
        // 候補の根拠は、範囲の決まりに合う一致だけ
        // 範囲の決まりに合う一致が指すものは、すべて候補になる
        // 根拠は、そのキャラクターか団体を指す一致のうち、最も強いもの
        // 人が判定した行は、変えも消しもしない
        // 同じキャラクターか団体の候補は1件
        // 戻り値は実行した操作と一致し、「成功」はコミットできたときだけ返す
        the_generate_outcome_reports_the_steps_that_ran(
            outcome,
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
        ),
{
    unimplemented!()
}

} // verus!
