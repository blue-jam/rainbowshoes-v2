//! Makes the candidates of one product (plans/m3-candidates.md).

// The planned signatures take `&Vec`.
#![allow(clippy::ptr_arg)]

use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use vstd::prelude::*;

use crate::candidate_store::{self as store, Everyone, Scope};
use crate::db::Db;
use crate::matching::{Names, Words, find_names, find_work_names, length};
use rainbowshoes_domain::candidate::{
    Candidate, CandidateChange, Hit, Member, Span, StoredCandidate, plan_candidate_changes,
    select_candidates,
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
    db: Db,
    words: Words,
    /// Every character's full name, and the import they were read after.
    everyone: Option<(i64, Arc<Names>)>,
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

// TRUSTED: all from one snapshot of the database (candidate_store.rs, matching.rs):
// - The scope of a product with a work: that work and the works related to it (one step of
//   `work_relations`). Characters whose primary work, or a row of `character_works`, is in the
//   scope; the groups of those works; every `group_members` row of those groups. Names looked for:
//   full names, aliases, given names, family names and group names. `work_names` holds every place
//   the name or a nickname of a work in the scope occurs.
// - Without a work: the full name of every character, nothing else; `work_names` and `members` are
//   empty. Names under three characters, which the rules never count there, are left out. The
//   names are read again after each committed import, the only thing that changes them.
// - The product's name and text, line by line. Names and lines are normalized alike (NFKC, white
//   space removed, lower case); a match never crosses lines. Every occurrence is reported,
//   overlaps included, with the registered name, its kind and its character or group, and
//   `on_boundary` and `latin` as `Hit` defines them.
// - `stored`: every saved candidate of the product. `made_from`: what was read.
// The `ensures` states none of this; tests on PostgreSQL and on fixed texts check it
// (tests/candidates.rs), with a Latin name right next to kana among them.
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
    match read_material(generator, product_id).await {
        Ok(material) => {
            tracing::info!(
                product_id,
                has_work = material.has_work,
                hits = material.hits.len(),
                stored = material.stored.len(),
                "Read what the candidates are made from"
            );
            Some(material)
        }
        Err(error) => {
            tracing::error!(
                product_id,
                error = %format!("{error:#}"),
                "Reading what the candidates are made from failed"
            );
            None
        }
    }
}

// TRUSTED: in one transaction, writes the changes of this product, each with
// the term, kind and field of `material.hits[found[..].hit]`, and records `material.made_from` as it
// is, reading nothing again. It never writes the judgement columns. An insert whose pair got a row
// meanwhile does nothing, and updates and deletes touch only rows that still have no judgement, so
// what a person decides between the load and the save stays. When another making of the same
// product was saved in between, it writes nothing and returns false. It returns true only when the commit
// was confirmed; false after a lost answer to COMMIT leaves the outcome unknown (candidate_store.rs).
// The `ensures` states none of this; tests on PostgreSQL check it (tests/candidates.rs).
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
    tracing::info!(
        product_id,
        candidates = found.len(),
        changes = changes.len(),
        "Saving a product's candidates"
    );
    let saved = store::save(
        generator.db.pool(),
        product_id,
        &material.made_from,
        &material.hits,
        &material.stored,
        found,
        changes,
    );
    match saved.await {
        Ok(()) => {
            tracing::info!(product_id, "Saving a product's candidates committed");
            true
        }
        Err(error) => {
            tracing::error!(product_id, %error, "Saving a product's candidates failed");
            false
        }
    }
}

/// Makes the candidates of one product and saves them.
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
    let ghost before = generator.steps();
    let ghost product = product_id@;
    let material = match load_material(generator, product_id).await {
        Some(material) => material,
        None => {
            proof {
                let ran = seq![CandidateStep::Loaded(product, None)];
                assert(generator.steps() =~= before + ran);
            }
            return GenerateOutcome::LoadFailed;
        },
    };
    let found = select_candidates(
        &material.hits,
        &material.work_names,
        &material.members,
        material.has_work,
    );
    let changes = plan_candidate_changes(&material.stored, &found);
    // One try only: no outcome stands for two saves.
    let committed = save_candidates(generator, product_id, &material, &found, &changes).await;
    let outcome = if committed {
        GenerateOutcome::Committed
    } else {
        GenerateOutcome::SaveFailed
    };
    proof {
        let ran = seq![
            CandidateStep::Loaded(product, Some(material)),
            CandidateStep::Saved(product, material, found@, changes@, committed),
        ];
        assert(generator.steps() =~= before + ran);
        assert(what_is_saved_follows_the_candidate_rules(material, found@, changes@));
        assert(saved_what_the_rules_allow(ran, product, committed));
    }
    outcome
}

} // verus!

/// The version of the rules, the search and the dictionary. Raise it when any of them changes, and
/// every product's candidates are made again.
const RULES: i32 = 1;

impl Generator {
    /// `dictionary` is Sudachi's `system_core.dic`, held in memory until this is dropped.
    pub fn new(db: Db, dictionary: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            db,
            words: Words::open(dictionary)?,
            everyone: None,
        })
    }
}

/// Reads one product and finds the names in it.
async fn read_material(generator: &mut Generator, product_id: &str) -> anyhow::Result<Material> {
    let known = generator.everyone.as_ref().map(|(import, _)| *import);
    let loaded = store::load(generator.db.pool(), product_id, RULES, known)
        .await
        .context("reading the database failed")?;
    let detail = loaded.detail.as_deref();
    let (names, members, work_names, has_work) = match loaded.scope {
        Scope::Works {
            names,
            members,
            work_names,
        } => {
            let work_names = find_work_names(&work_names, &loaded.name, detail)?;
            (Arc::new(Names::new(names)?), members, work_names, true)
        }
        Scope::Everything(everyone) => {
            let names = everyones_names(generator, everyone).await?;
            (names, Vec::new(), Vec::new(), false)
        }
    };
    Ok(Material {
        has_work,
        hits: find_names(&names, &generator.words, &loaded.name, detail)?,
        made_from: loaded.made_from,
        work_names,
        members,
        stored: loaded.stored,
    })
}

/// Every character's full name, prepared again only when they were read again.
async fn everyones_names(
    generator: &mut Generator,
    everyone: Everyone,
) -> anyhow::Result<Arc<Names>> {
    match everyone {
        Everyone::Unchanged => {
            let (_, names) = generator.everyone.as_ref().context("no names were kept")?;
            Ok(names.clone())
        }
        Everyone::Read { import, mut names } => {
            // The old ones go first: a set takes hundreds of megabytes.
            generator.everyone = None;
            let shortest = 3;
            names.retain(|name| length(&name.term) >= shortest);
            // Preparing them takes seconds of computing.
            let names = Arc::new(tokio::task::spawn_blocking(|| Names::new(names)).await??);
            tracing::info!(names = names.len(), "Prepared every character's full name");
            // Before the first import nothing tells whether the names have changed.
            generator.everyone = import.map(|import| (import, names.clone()));
            Ok(names)
        }
    }
}

/// How one round of making candidates went, in products.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Round {
    pub committed: usize,
    pub failed: usize,
}

/// The products whose candidates were never made, or were made from something else than now.
pub(crate) async fn outdated_products(db: &Db) -> anyhow::Result<Vec<String>> {
    store::outdated_products(db.pool(), RULES)
        .await
        .context("choosing the products failed")
}

/// Makes the candidates of every product that changed since they were made. A product that fails is
/// tried again in the next round.
pub async fn generate_outdated(generator: &mut Generator) -> anyhow::Result<Round> {
    let products = outdated_products(&generator.db).await?;
    tracing::info!(products = products.len(), "Making candidates");
    let mut round = Round {
        committed: 0,
        failed: 0,
    };
    for product in &products {
        match generate_candidates(generator, product).await {
            GenerateOutcome::Committed => round.committed += 1,
            GenerateOutcome::LoadFailed | GenerateOutcome::SaveFailed => round.failed += 1,
        }
    }
    let (made, without_candidates) = store::counts(generator.db.pool())
        .await
        .context("counting the candidates failed")?;
    tracing::info!(
        committed = round.committed,
        failed = round.failed,
        made,
        without_candidates,
        "Made candidates"
    );
    Ok(round)
}

#[cfg(test)]
// Many examples read their values only in the proof.
#[allow(unused_variables, dead_code)]
mod spots {
    use super::*;
    use rainbowshoes_domain::candidate::{Field, TermKind};
    #[cfg(verus_only)]
    use rainbowshoes_domain::candidate::{
        each_change_fits_the_rows, every_candidate_has_a_usable_hit, every_candidate_is_saved,
        every_stale_row_is_deleted, every_usable_hit_has_its_candidates, is_listed, is_member,
        is_usable, judged_rows_are_left_alone, no_pair_is_listed_twice, nothing_is_changed_twice,
        same_pair, supports, the_evidence_is_the_strongest, touched, written,
    };
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// The outcome is consistent with exactly these steps, run after `before`.
    spec fn reports(
        outcome: GenerateOutcome,
        before: Seq<CandidateStep>,
        ran: Seq<CandidateStep>,
        asked: Seq<char>,
    ) -> bool {
        the_generate_outcome_reports_the_steps_that_ran(outcome, before, before + ran, asked)
    }

    /// The steps of a run that read `material` and tried to save.
    spec fn a_run(
        asked: Seq<char>,
        material: Material,
        found: Seq<Candidate>,
        changes: Seq<CandidateChange>,
        committed: bool,
    ) -> Seq<CandidateStep> {
        seq![
            CandidateStep::Loaded(asked, Some(material)),
            CandidateStep::Saved(asked, material, found, changes, committed),
        ]
    }

    /// Only `ran` itself explains a history that grew by `ran`.
    proof fn only_these_steps(before: Seq<CandidateStep>, ran: Seq<CandidateStep>, asked: Seq<char>)
        ensures
            forall|outcome: GenerateOutcome| #[trigger]
                reports(outcome, before, ran, asked) == the_generate_steps_of_the_outcome(
                    outcome,
                    ran,
                    asked,
                ),
    {
        assert forall|other: Seq<CandidateStep>|
            before + ran == #[trigger] (before + other) implies other == ran by {
            assert(other =~= (before + other).skip(before.len() as int));
            assert(ran =~= (before + ran).skip(before.len() as int));
        }
    }

    /// A product with a work whose name holds the full name of character "a". Character "b" was
    /// saved before, was not judged, and is not found any more.
    fn a_is_found() -> (r: (Material, Vec<Candidate>, Vec<CandidateChange>))
        ensures
            r.0.has_work,
            r.0.hits@.len() == 1,
            r.0.hits@[0].subject@ == "a"@,
            r.0.stored@.len() == 1,
            r.0.stored@[0].subject@ == "b"@,
            r.1@.len() == 1,
            r.1@[0].subject@ == "a"@,
            r.1@[0].hit == 0,
            r.2@ == seq![CandidateChange::Insert { found: 0 }, CandidateChange::Delete { row: 0 }],
            what_is_saved_follows_the_candidate_rules(r.0, r.1@, r.2@),
            !what_is_saved_follows_the_candidate_rules(r.0, Seq::empty(), Seq::empty()),
    {
        let hit = Hit {
            term: "a".to_string(),
            span: Span { field: Field::ProductName, line: 0, start: 0, end: 4 },
            kind: TermKind::FullName,
            subject: "a".to_string(),
            on_boundary: true,
            latin: false,
        };
        let material = Material {
            has_work: true,
            made_from: "v1".to_string(),
            hits: vec![hit],
            work_names: Vec::new(),
            members: Vec::new(),
            stored: vec![StoredCandidate { group: false, subject: "b".to_string(), judged: false }],
        };
        let found = vec![Candidate { group: false, subject: "a".to_string(), hit: 0 }];
        let changes = vec![
            CandidateChange::Insert { found: 0 },
            CandidateChange::Delete { row: 0 },
        ];
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            let hits = material.hits@;
            assert(is_usable(hits[0], hits, material.work_names@, true));
            assert(supports(hits[0], false, "a"@, material.members@));
            assert(found@[0].subject@ == "a"@);
            assert(is_listed(found@, false, "a"@));
            assert(!is_listed(Seq::empty(), false, "a"@));
            assert(written(changes@[0]) == Some(0int));
            assert(touched(changes@[1]) == Some(0int));
            assert(changes@ =~= seq![
                CandidateChange::Insert { found: 0 },
                CandidateChange::Delete { row: 0 },
            ]);
        }
        (material, found, changes)
    }

    /// A product without a work, in whose text no name occurs, with nothing saved before.
    fn nothing_is_found() -> (material: Material)
        ensures
            !material.has_work,
            material.hits@.len() == 0,
            material.stored@.len() == 0,
            what_is_saved_follows_the_candidate_rules(material, Seq::empty(), Seq::empty()),
    {
        Material {
            has_work: false,
            made_from: "v1".to_string(),
            hits: Vec::new(),
            work_names: Vec::new(),
            members: Vec::new(),
            stored: Vec::new(),
        }
    }

    /// pdd_spot: a failed load, a failed commit and a commit are each reported by their own
    /// outcome and by neither of the other two.
    #[test]
    fn spot_the_outcome_matches_the_steps() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();

            let unread = seq![CandidateStep::Loaded(asked, None)];
            only_these_steps(before, unread, asked);
            assert(reports(GenerateOutcome::LoadFailed, before, unread, asked));
            assert(!reports(GenerateOutcome::SaveFailed, before, unread, asked));
            assert(!reports(GenerateOutcome::Committed, before, unread, asked));

            let failed = a_run(asked, material, found@, changes@, false);
            only_these_steps(before, failed, asked);
            assert(failed[1] == CandidateStep::Saved(asked, material, found@, changes@, false));
            assert(!reports(GenerateOutcome::LoadFailed, before, failed, asked));
            assert(reports(GenerateOutcome::SaveFailed, before, failed, asked));
            assert(!reports(GenerateOutcome::Committed, before, failed, asked));

            let done = a_run(asked, material, found@, changes@, true);
            only_these_steps(before, done, asked);
            assert(done[1] == CandidateStep::Saved(asked, material, found@, changes@, true));
            assert(!reports(GenerateOutcome::LoadFailed, before, done, asked));
            assert(!reports(GenerateOutcome::SaveFailed, before, done, asked));
            assert(reports(GenerateOutcome::Committed, before, done, asked));
        }
    }

    /// pdd_spot: a run that found nothing still saves, and is a success only if that commit went
    /// through.
    #[test]
    fn spot_finding_nothing_is_a_success_only_when_committed() {
        let material = nothing_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();

            let done = a_run(asked, material, Seq::empty(), Seq::empty(), true);
            only_these_steps(before, done, asked);
            assert(reports(GenerateOutcome::Committed, before, done, asked));

            let failed = a_run(asked, material, Seq::empty(), Seq::empty(), false);
            only_these_steps(before, failed, asked);
            assert(failed[1] == CandidateStep::Saved(
                asked,
                material,
                Seq::empty(),
                Seq::empty(),
                false,
            ));
            assert(reports(GenerateOutcome::SaveFailed, before, failed, asked));
            assert(!reports(GenerateOutcome::Committed, before, failed, asked));

            let unsaved = seq![CandidateStep::Loaded(asked, Some(material))];
            only_these_steps(before, unsaved, asked);
            assert(unsaved[0] != CandidateStep::Loaded(asked, None));
            assert(!reports(GenerateOutcome::LoadFailed, before, unsaved, asked));
            assert(!reports(GenerateOutcome::SaveFailed, before, unsaved, asked));
            assert(!reports(GenerateOutcome::Committed, before, unsaved, asked));
        }
    }

    /// pdd_spot: only the steps of this run count: a commit made before it is not its success.
    #[test]
    fn spot_an_earlier_commit_is_not_this_runs_success() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = a_run(asked, material, found@, changes@, true);

            let unread = seq![CandidateStep::Loaded(asked, None)];
            only_these_steps(before, unread, asked);
            assert(reports(GenerateOutcome::LoadFailed, before, unread, asked));
            assert(!reports(GenerateOutcome::Committed, before, unread, asked));

            let nothing = Seq::<CandidateStep>::empty();
            only_these_steps(before, nothing, asked);
            assert(!reports(GenerateOutcome::LoadFailed, before, nothing, asked));
            assert(!reports(GenerateOutcome::SaveFailed, before, nothing, asked));
            assert(!reports(GenerateOutcome::Committed, before, nothing, asked));

            let again = a_run(asked, material, found@, changes@, true);
            only_these_steps(before, again, asked);
            assert(reports(GenerateOutcome::Committed, before, again, asked));
        }
    }

    /// pdd_spot: steps on another product are not reported as this product's, whether it was read,
    /// written, or both.
    #[test]
    fn spot_another_products_steps_are_not_reported() {
        let (material, found, changes) = a_is_found();
        proof {
            reveal_strlit("1");
            reveal_strlit("2");
            let (asked, other) = ("1"@, "2"@);
            assert(asked[0] != other[0]);
            let before = Seq::<CandidateStep>::empty();

            let unread = seq![CandidateStep::Loaded(other, None)];
            only_these_steps(before, unread, asked);
            assert(unread[0] != CandidateStep::Loaded(asked, None));
            assert(!reports(GenerateOutcome::LoadFailed, before, unread, asked));

            let both = a_run(other, material, found@, changes@, true);
            only_these_steps(before, both, asked);
            assert(both[0] == CandidateStep::Loaded(other, Some(material)));
            assert(!reports(GenerateOutcome::Committed, before, both, asked));

            let written_to_other = seq![
                CandidateStep::Loaded(asked, Some(material)),
                CandidateStep::Saved(other, material, found@, changes@, true),
            ];
            only_these_steps(before, written_to_other, asked);
            assert(written_to_other[1] == CandidateStep::Saved(
                other,
                material,
                found@,
                changes@,
                true,
            ));
            assert(!reports(GenerateOutcome::Committed, before, written_to_other, asked));

            let failed_on_other = seq![
                CandidateStep::Loaded(asked, Some(material)),
                CandidateStep::Saved(other, material, found@, changes@, false),
            ];
            only_these_steps(before, failed_on_other, asked);
            assert(failed_on_other[1] == CandidateStep::Saved(
                other,
                material,
                found@,
                changes@,
                false,
            ));
            assert(!reports(GenerateOutcome::SaveFailed, before, failed_on_other, asked));
        }
    }

    /// pdd_spot: a save that is not of what this run read, or not what the rules choose from it,
    /// is reported neither as a success nor as a failed save.
    #[test]
    fn spot_a_save_of_something_else_is_not_reported() {
        let (material, found, changes) = a_is_found();
        let unrelated = nothing_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            assert(material != unrelated);

            let other_done = seq![
                CandidateStep::Loaded(asked, Some(unrelated)),
                CandidateStep::Saved(asked, material, found@, changes@, true),
            ];
            only_these_steps(before, other_done, asked);
            assert(other_done[0] == CandidateStep::Loaded(asked, Some(unrelated)));
            assert(other_done[1] == CandidateStep::Saved(asked, material, found@, changes@, true));
            assert(!reports(GenerateOutcome::Committed, before, other_done, asked));
            assert(!reports(GenerateOutcome::SaveFailed, before, other_done, asked));

            let other_failed = seq![
                CandidateStep::Loaded(asked, Some(unrelated)),
                CandidateStep::Saved(asked, material, found@, changes@, false),
            ];
            only_these_steps(before, other_failed, asked);
            assert(other_failed[0] == CandidateStep::Loaded(asked, Some(unrelated)));
            assert(other_failed[1] == CandidateStep::Saved(asked, material, found@, changes@, false));
            assert(!reports(GenerateOutcome::Committed, before, other_failed, asked));
            assert(!reports(GenerateOutcome::SaveFailed, before, other_failed, asked));

            // "a" was read in the product's name, but no candidate was saved.
            let dropped_done = a_run(asked, material, Seq::empty(), Seq::empty(), true);
            only_these_steps(before, dropped_done, asked);
            assert(dropped_done[1] == CandidateStep::Saved(
                asked,
                material,
                Seq::empty(),
                Seq::empty(),
                true,
            ));
            assert(!reports(GenerateOutcome::Committed, before, dropped_done, asked));
            assert(!reports(GenerateOutcome::SaveFailed, before, dropped_done, asked));

            let dropped_failed = a_run(asked, material, Seq::empty(), Seq::empty(), false);
            only_these_steps(before, dropped_failed, asked);
            assert(dropped_failed[1] == CandidateStep::Saved(
                asked,
                material,
                Seq::empty(),
                Seq::empty(),
                false,
            ));
            assert(!reports(GenerateOutcome::Committed, before, dropped_failed, asked));
            assert(!reports(GenerateOutcome::SaveFailed, before, dropped_failed, asked));
        }
    }

    /// pdd_spot: after a commit went through, the run is not reported as a failed save, even if an
    /// earlier try failed.
    #[test]
    fn spot_a_commit_after_a_failed_try_is_not_a_failure() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            let ran = a_run(asked, material, found@, changes@, false).push(
                CandidateStep::Saved(asked, material, found@, changes@, true),
            );
            only_these_steps(before, ran, asked);
            assert(ran.len() == 3);
            assert(!reports(GenerateOutcome::SaveFailed, before, ran, asked));
            assert(!reports(GenerateOutcome::LoadFailed, before, ran, asked));
        }
    }

    /// pdd_refute: a failed commit is not a success.
    #[cfg(pdd_refute = "failed_candidate_commit_is_a_success")]
    #[test]
    fn refute_failed_candidate_commit_is_a_success() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            let failed = a_run(asked, material, found@, changes@, false);
            only_these_steps(before, failed, asked);
            assert(failed[1] == CandidateStep::Saved(asked, material, found@, changes@, false));
            assert(reports(GenerateOutcome::Committed, before, failed, asked));
        }
    }

    /// pdd_refute: a commit is not reported as a failed save.
    #[cfg(pdd_refute = "commit_is_a_failed_save")]
    #[test]
    fn refute_commit_is_a_failed_save() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            let done = a_run(asked, material, found@, changes@, true);
            only_these_steps(before, done, asked);
            assert(done[1] == CandidateStep::Saved(asked, material, found@, changes@, true));
            assert(reports(GenerateOutcome::SaveFailed, before, done, asked));
        }
    }

    /// pdd_refute: a failed load is not a success.
    #[cfg(pdd_refute = "failed_load_is_a_success")]
    #[test]
    fn refute_failed_load_is_a_success() {
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            let unread = seq![CandidateStep::Loaded(asked, None)];
            only_these_steps(before, unread, asked);
            assert(reports(GenerateOutcome::Committed, before, unread, asked));
        }
    }

    /// pdd_refute: a run that read the product and saved is not a failed load.
    #[cfg(pdd_refute = "commit_is_a_failed_load")]
    #[test]
    fn refute_commit_is_a_failed_load() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            let done = a_run(asked, material, found@, changes@, true);
            only_these_steps(before, done, asked);
            assert(reports(GenerateOutcome::LoadFailed, before, done, asked));
        }
    }

    /// pdd_refute: finding nothing is not a success when nothing was saved.
    #[cfg(pdd_refute = "nothing_found_needs_no_commit")]
    #[test]
    fn refute_nothing_found_needs_no_commit() {
        let material = nothing_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            let unsaved = seq![CandidateStep::Loaded(asked, Some(material))];
            only_these_steps(before, unsaved, asked);
            assert(reports(GenerateOutcome::Committed, before, unsaved, asked));
        }
    }

    /// pdd_refute: a commit made before this run is not its success.
    #[cfg(pdd_refute = "earlier_commit_is_a_success")]
    #[test]
    fn refute_earlier_commit_is_a_success() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = a_run(asked, material, found@, changes@, true);
            let nothing = Seq::<CandidateStep>::empty();
            only_these_steps(before, nothing, asked);
            assert(reports(GenerateOutcome::Committed, before, nothing, asked));
        }
    }

    /// pdd_refute: a commit to another product is not a success.
    #[cfg(pdd_refute = "other_products_commit_is_a_success")]
    #[test]
    fn refute_other_products_commit_is_a_success() {
        let (material, found, changes) = a_is_found();
        proof {
            reveal_strlit("1");
            reveal_strlit("2");
            let (asked, other) = ("1"@, "2"@);
            assert(asked[0] != other[0]);
            let before = Seq::<CandidateStep>::empty();
            let both = a_run(other, material, found@, changes@, true);
            only_these_steps(before, both, asked);
            assert(both[0] == CandidateStep::Loaded(other, Some(material)));
            assert(reports(GenerateOutcome::Committed, before, both, asked));
        }
    }

    /// pdd_refute: committing no candidate when one was found is not a success.
    #[cfg(pdd_refute = "dropped_candidate_is_a_success")]
    #[test]
    fn refute_dropped_candidate_is_a_success() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            let ran = a_run(asked, material, Seq::empty(), Seq::empty(), true);
            only_these_steps(before, ran, asked);
            assert(reports(GenerateOutcome::Committed, before, ran, asked));
        }
    }

    /// pdd_refute: a run whose last try was committed is not a failed save.
    #[cfg(pdd_refute = "commit_after_a_failed_try_is_a_failure")]
    #[test]
    fn refute_commit_after_a_failed_try_is_a_failure() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = Seq::<CandidateStep>::empty();
            let ran = a_run(asked, material, found@, changes@, false).push(
                CandidateStep::Saved(asked, material, found@, changes@, true),
            );
            only_these_steps(before, ran, asked);
            assert(reports(GenerateOutcome::SaveFailed, before, ran, asked));
        }
    }

    fn span(start: usize, end: usize) -> (s: Span)
        ensures
            s == (Span { field: Field::ProductName, line: 0, start, end }),
    {
        Span { field: Field::ProductName, line: 0, start, end }
    }

    fn hit_at(start: usize, end: usize) -> (hit: Hit)
        ensures
            hit.span == (Span { field: Field::ProductName, line: 0, start, end }),
    {
        Hit {
            term: "a".to_string(),
            span: span(start, end),
            kind: TermKind::FullName,
            subject: "a".to_string(),
            on_boundary: true,
            latin: false,
        }
    }

    fn row(group: bool, subject: &str) -> (row: StoredCandidate)
        ensures
            row.group == group,
            row.subject@ == subject@,
    {
        StoredCandidate { group, subject: subject.to_string(), judged: false }
    }

    fn read(hits: Vec<Hit>, work_names: Vec<Span>, stored: Vec<StoredCandidate>) -> (m: Material)
        ensures
            m.hits == hits,
            m.work_names == work_names,
            m.stored == stored,
    {
        Material {
            has_work: true,
            made_from: "v1".to_string(),
            hits,
            work_names,
            members: Vec::new(),
            stored,
        }
    }

    /// Histories that differ in their last step are different.
    proof fn the_last_step_tells_them_apart(before: Seq<CandidateStep>)
        ensures
            forall|a: CandidateStep, b: CandidateStep| #[trigger]
                before.push(a) == #[trigger] before.push(b) ==> a == b,
    {
        assert forall|a: CandidateStep, b: CandidateStep| #[trigger]
            before.push(a) == #[trigger] before.push(b) implies a == b by {
            assert(before.push(a).last() == a);
            assert(before.push(b).last() == b);
        }
    }

    /// pdd_spot: what was read is well formed when nothing could be read, when it is empty, and
    /// when its spans are in order (an empty one too) and each saved pair is there once: a
    /// character and a group may share an ID, and two characters may be saved.
    #[test]
    fn spot_a_well_formed_material() {
        let empty = read(Vec::new(), Vec::new(), Vec::new());
        let full = read(
            vec![hit_at(0, 4), hit_at(5, 5)],
            vec![span(2, 6), span(7, 7)],
            vec![row(false, "a"), row(true, "a"), row(false, "b")],
        );
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            assert(the_material_is_well_formed(None));
            assert(the_material_is_well_formed(Some(empty)));
            assert(the_material_is_well_formed(Some(full)));
        }
    }

    /// pdd_spot: one hit that ends before it starts, even after a good one, is not well formed.
    #[test]
    fn spot_a_reversed_hit_is_not_well_formed() {
        let material = read(
            vec![hit_at(0, 4), hit_at(5, 4)],
            vec![span(2, 6)],
            vec![row(false, "a")],
        );
        proof {
            assert(every_span_is_in_order(Seq::empty(), material.work_names@));
            assert(no_two_stored_rows_share_a_pair(material.stored@));
            assert(material.hits@[1].span.start > material.hits@[1].span.end);
            assert(!the_material_is_well_formed(Some(material)));
        }
    }

    /// pdd_spot: one work name that ends before it starts, even after a good one, is not well
    /// formed.
    #[test]
    fn spot_a_reversed_work_name_is_not_well_formed() {
        let material = read(
            vec![hit_at(0, 4)],
            vec![span(2, 6), span(8, 7)],
            vec![row(false, "a")],
        );
        proof {
            assert(every_span_is_in_order(material.hits@, Seq::empty()));
            assert(no_two_stored_rows_share_a_pair(material.stored@));
            assert(material.work_names@[1].start > material.work_names@[1].end);
            assert(!the_material_is_well_formed(Some(material)));
        }
    }

    /// pdd_spot: a character, or a group, saved in two rows is not well formed.
    #[test]
    fn spot_a_pair_saved_twice_is_not_well_formed() {
        let character = read(
            vec![hit_at(0, 4)],
            vec![span(2, 6)],
            vec![row(false, "a"), row(true, "a"), row(false, "a")],
        );
        let group = read(
            vec![hit_at(0, 4)],
            vec![span(2, 6)],
            vec![row(true, "a"), row(true, "a")],
        );
        proof {
            assert(every_span_is_in_order(character.hits@, character.work_names@));
            assert(character.stored@[0].subject@ == character.stored@[2].subject@);
            assert(!the_material_is_well_formed(Some(character)));
            assert(every_span_is_in_order(group.hits@, group.work_names@));
            assert(group.stored@[0].subject@ == group.stored@[1].subject@);
            assert(!the_material_is_well_formed(Some(group)));
        }
    }

    /// pdd_spot: a load adds one step with the product asked for and what was read, or that
    /// nothing could be read. Another product or another content is not that load.
    #[test]
    fn spot_a_load_is_recorded_with_what_was_read() {
        let (material, found, changes) = a_is_found();
        let unrelated = nothing_is_found();
        proof {
            reveal_strlit("1");
            reveal_strlit("2");
            let (asked, other) = ("1"@, "2"@);
            assert(asked[0] != other[0]);
            let before = a_run(other, material, found@, changes@, true);
            the_last_step_tells_them_apart(before);
            let loaded = before.push(CandidateStep::Loaded(asked, Some(material)));
            let unread = before.push(CandidateStep::Loaded(asked, None));

            assert(the_material_load_was_recorded(before, loaded, asked, Some(material)));
            assert(the_material_load_was_recorded(before, unread, asked, None));
            // Another product.
            assert(!the_material_load_was_recorded(before, loaded, other, Some(material)));
            assert(!the_material_load_was_recorded(before, unread, other, None));
            // Another content.
            assert(material != unrelated);
            assert(!the_material_load_was_recorded(before, loaded, asked, Some(unrelated)));
            assert(!the_material_load_was_recorded(before, loaded, asked, None));
            assert(!the_material_load_was_recorded(before, unread, asked, Some(material)));
        }
    }

    /// pdd_spot: a load adds exactly one step, a load, and keeps the steps before it.
    #[test]
    fn spot_a_load_adds_one_step_to_the_history() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = a_run(asked, material, found@, changes@, true);
            the_last_step_tells_them_apart(before);
            let step = CandidateStep::Loaded(asked, Some(material));
            let read = Some(material);

            assert(the_material_load_was_recorded(before, before.push(step), asked, read));
            // Nothing recorded, or recorded twice.
            assert(before.len() != before.push(step).len());
            assert(!the_material_load_was_recorded(before, before, asked, read));
            let twice = before.push(step).push(step);
            assert(twice.len() != before.push(step).len());
            assert(!the_material_load_was_recorded(before, twice, asked, read));
            // The history was lost, or a step of it was changed.
            let lost = seq![step];
            assert(lost.len() != before.push(step).len());
            assert(!the_material_load_was_recorded(before, lost, asked, read));
            let changed = a_run(asked, material, found@, changes@, false).push(step);
            assert(changed[1] == CandidateStep::Saved(asked, material, found@, changes@, false));
            assert(before.push(step)[1] == before[1]);
            assert(!the_material_load_was_recorded(before, changed, asked, read));
            // A save is not a load.
            let saved = before.push(CandidateStep::Saved(asked, material, found@, changes@, true));
            assert(!the_material_load_was_recorded(before, saved, asked, read));
        }
    }

    /// pdd_spot: a save adds one step with the product, what was read, the candidates, the
    /// changes and whether it was committed. A record with any one of them different is not that
    /// save.
    #[test]
    fn spot_a_save_is_recorded_with_what_it_wrote() {
        let (material, found, changes) = a_is_found();
        let unrelated = nothing_is_found();
        proof {
            reveal_strlit("1");
            reveal_strlit("2");
            let (asked, other) = ("1"@, "2"@);
            assert(asked[0] != other[0]);
            let (f, c) = (found@, changes@);
            let before = seq![CandidateStep::Loaded(asked, Some(material))];
            the_last_step_tells_them_apart(before);
            let done = before.push(CandidateStep::Saved(asked, material, f, c, true));
            let failed = before.push(CandidateStep::Saved(asked, material, f, c, false));

            assert(the_candidate_save_was_recorded(before, done, asked, material, f, c, true));
            assert(the_candidate_save_was_recorded(before, failed, asked, material, f, c, false));
            // Another product.
            assert(!the_candidate_save_was_recorded(before, done, other, material, f, c, true));
            // Another content was read.
            assert(material != unrelated);
            assert(!the_candidate_save_was_recorded(before, done, asked, unrelated, f, c, true));
            // Other candidates.
            let no_candidate = Seq::<Candidate>::empty();
            assert(f.len() != no_candidate.len());
            assert(!the_candidate_save_was_recorded(
                before,
                done,
                asked,
                material,
                no_candidate,
                c,
                true,
            ));
            // Other changes: the delete is missing.
            let only_insert = seq![CandidateChange::Insert { found: 0 }];
            assert(c.len() != only_insert.len());
            assert(!the_candidate_save_was_recorded(
                before,
                done,
                asked,
                material,
                f,
                only_insert,
                true,
            ));
            // The other ending.
            assert(!the_candidate_save_was_recorded(before, done, asked, material, f, c, false));
            assert(!the_candidate_save_was_recorded(before, failed, asked, material, f, c, true));
        }
    }

    /// pdd_spot: a save adds exactly one step, a save, and keeps the steps before it.
    #[test]
    fn spot_a_save_adds_one_step_to_the_history() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let (f, c) = (found@, changes@);
            let before = seq![CandidateStep::Loaded(asked, Some(material))];
            the_last_step_tells_them_apart(before);
            let step = CandidateStep::Saved(asked, material, f, c, true);

            assert(the_candidate_save_was_recorded(
                before,
                before.push(step),
                asked,
                material,
                f,
                c,
                true,
            ));
            // Nothing recorded, or recorded twice.
            assert(before.len() != before.push(step).len());
            assert(!the_candidate_save_was_recorded(before, before, asked, material, f, c, true));
            let twice = before.push(step).push(step);
            assert(twice.len() != before.push(step).len());
            assert(!the_candidate_save_was_recorded(before, twice, asked, material, f, c, true));
            // The history was lost, or a step of it was changed.
            let lost = seq![step];
            assert(lost.len() != before.push(step).len());
            assert(!the_candidate_save_was_recorded(before, lost, asked, material, f, c, true));
            let changed = seq![CandidateStep::Loaded(asked, None), step];
            assert(changed[0] == CandidateStep::Loaded(asked, None));
            assert(before.push(step)[0] == before[0]);
            assert(!the_candidate_save_was_recorded(before, changed, asked, material, f, c, true));
            // A load is not a save.
            let loaded = before.push(CandidateStep::Loaded(asked, Some(material)));
            assert(!the_candidate_save_was_recorded(before, loaded, asked, material, f, c, true));
        }
    }

    /// pdd_refute: a hit that ends before it starts is not well formed.
    #[cfg(pdd_refute = "reversed_hit_is_well_formed")]
    #[test]
    fn refute_reversed_hit_is_well_formed() {
        let material = read(
            vec![hit_at(0, 4), hit_at(5, 4)],
            vec![span(2, 6)],
            vec![row(false, "a")],
        );
        proof {
            assert(material.hits@[1].span.start > material.hits@[1].span.end);
            assert(the_material_is_well_formed(Some(material)));
        }
    }

    /// pdd_refute: a work name that ends before it starts is not well formed.
    #[cfg(pdd_refute = "reversed_work_name_is_well_formed")]
    #[test]
    fn refute_reversed_work_name_is_well_formed() {
        let material = read(
            vec![hit_at(0, 4)],
            vec![span(2, 6), span(8, 7)],
            vec![row(false, "a")],
        );
        proof {
            assert(material.work_names@[1].start > material.work_names@[1].end);
            assert(the_material_is_well_formed(Some(material)));
        }
    }

    /// pdd_refute: a group saved in two rows is not well formed.
    #[cfg(pdd_refute = "pair_saved_twice_is_well_formed")]
    #[test]
    fn refute_pair_saved_twice_is_well_formed() {
        let group = read(
            vec![hit_at(0, 4)],
            vec![span(2, 6)],
            vec![row(true, "a"), row(true, "a")],
        );
        proof {
            assert(group.stored@[0].subject@ == group.stored@[1].subject@);
            assert(the_material_is_well_formed(Some(group)));
        }
    }

    /// pdd_refute: a load of product 1 is not recorded as a load of product 2.
    #[cfg(pdd_refute = "load_is_recorded_for_another_product")]
    #[test]
    fn refute_load_is_recorded_for_another_product() {
        let (material, found, changes) = a_is_found();
        proof {
            reveal_strlit("1");
            reveal_strlit("2");
            let (asked, other) = ("1"@, "2"@);
            assert(asked[0] != other[0]);
            let before = a_run(other, material, found@, changes@, true);
            the_last_step_tells_them_apart(before);
            let loaded = before.push(CandidateStep::Loaded(asked, Some(material)));
            assert(the_material_load_was_recorded(before, loaded, other, Some(material)));
        }
    }

    /// pdd_refute: a load that left no step was not recorded.
    #[cfg(pdd_refute = "load_leaves_no_record")]
    #[test]
    fn refute_load_leaves_no_record() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let before = a_run(asked, material, found@, changes@, true);
            let step = CandidateStep::Loaded(asked, Some(material));
            assert(before.len() != before.push(step).len());
            assert(the_material_load_was_recorded(before, before, asked, Some(material)));
        }
    }

    /// pdd_refute: a save that failed is not recorded as committed.
    #[cfg(pdd_refute = "failed_save_is_recorded_as_committed")]
    #[test]
    fn refute_failed_save_is_recorded_as_committed() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let (f, c) = (found@, changes@);
            let before = seq![CandidateStep::Loaded(asked, Some(material))];
            the_last_step_tells_them_apart(before);
            let failed = before.push(CandidateStep::Saved(asked, material, f, c, false));
            assert(the_candidate_save_was_recorded(before, failed, asked, material, f, c, true));
        }
    }

    /// pdd_refute: a save that also deleted a row is not recorded as an insert alone.
    #[cfg(pdd_refute = "save_record_drops_a_change")]
    #[test]
    fn refute_save_record_drops_a_change() {
        let (material, found, changes) = a_is_found();
        proof {
            let asked = "1"@;
            let (f, c) = (found@, changes@);
            let before = seq![CandidateStep::Loaded(asked, Some(material))];
            the_last_step_tells_them_apart(before);
            let done = before.push(CandidateStep::Saved(asked, material, f, c, true));
            let only_insert = seq![CandidateChange::Insert { found: 0 }];
            assert(c.len() != only_insert.len());
            assert(the_candidate_save_was_recorded(
                before,
                done,
                asked,
                material,
                f,
                only_insert,
                true,
            ));
        }
    }

    /// A whole word in the product's name, on a line of its own.
    fn name_on_line(line: usize, kind: TermKind, subject: &str) -> (hit: Hit)
        ensures
            hit.span == (Span { field: Field::ProductName, line, start: 0, end: 4 }),
            hit.kind == kind,
            hit.subject@ == subject@,
            hit.on_boundary,
            !hit.latin,
    {
        Hit {
            term: subject.to_string(),
            span: Span { field: Field::ProductName, line, start: 0, end: 4 },
            kind,
            subject: subject.to_string(),
            on_boundary: true,
            latin: false,
        }
    }

    fn pick(group: bool, subject: &str, hit: usize) -> (candidate: Candidate)
        ensures
            candidate.group == group,
            candidate.subject@ == subject@,
            candidate.hit == hit,
    {
        Candidate { group, subject: subject.to_string(), hit }
    }

    fn judged_row(group: bool, subject: &str) -> (row: StoredCandidate)
        ensures
            row.group == group,
            row.subject@ == subject@,
            row.judged,
    {
        StoredCandidate { group, subject: subject.to_string(), judged: true }
    }

    fn unjudged_row(group: bool, subject: &str) -> (row: StoredCandidate)
        ensures
            row.group == group,
            row.subject@ == subject@,
            !row.judged,
    {
        StoredCandidate { group, subject: subject.to_string(), judged: false }
    }

    /// A product with a work, where no work name and no group member was read.
    fn with_a_work(hits: Vec<Hit>, stored: Vec<StoredCandidate>) -> (m: Material)
        ensures
            m.has_work,
            m.hits == hits,
            m.work_names@.len() == 0,
            m.members@.len() == 0,
            m.stored == stored,
    {
        Material {
            has_work: true,
            made_from: "v1".to_string(),
            hits,
            work_names: Vec::new(),
            members: Vec::new(),
            stored,
        }
    }

    /// The run that read `material` and committed these candidates and changes is a success.
    spec fn its_commit_is_a_success(
        material: Material,
        found: Seq<Candidate>,
        changes: Seq<CandidateChange>,
    ) -> bool {
        reports(
            GenerateOutcome::Committed,
            Seq::empty(),
            a_run("1"@, material, found, changes, true),
            "1"@,
        )
    }

    /// A commit is a success exactly when the rules allow what it saved.
    proof fn only_what_the_rules_allow_is_a_success(
        material: Material,
        found: Seq<Candidate>,
        changes: Seq<CandidateChange>,
    )
        ensures
            its_commit_is_a_success(material, found, changes)
                == what_is_saved_follows_the_candidate_rules(material, found, changes),
    {
        let ran = a_run("1"@, material, found, changes, true);
        only_these_steps(Seq::empty(), ran, "1"@);
        assert(ran[1] == CandidateStep::Saved("1"@, material, found, changes, true));
    }

    /// pdd_spot: CAND-1 alone is broken: "b" is a candidate, but its name was found only within a
    /// longer word.
    #[test]
    fn spot_a_candidate_without_a_usable_hit_is_not_saved() {
        let mut inside_a_word = name_on_line(1, TermKind::FullName, "b");
        inside_a_word.on_boundary = false;
        inside_a_word.span.end = 2;
        let material = with_a_work(
            vec![name_on_line(0, TermKind::FullName, "a"), inside_a_word],
            Vec::new(),
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0), pick(false, "b", 1)];
        let changes: Vec<CandidateChange> = vec![
            CandidateChange::Insert { found: 0 },
            CandidateChange::Insert { found: 1 },
        ];
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(!is_usable(hits[1], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(f[1].hit == 1);
            assert(written(c[0]) == Some(0int));
            assert(written(c[1]) == Some(1int));

            assert(!every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!candidates_follow_the_rules(hits, works, members, true, f));
            assert(changes_follow_the_candidate_rules(rows, f, c));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: CAND-2 alone is broken: "b" was found as well, but only "a" is a candidate.
    #[test]
    fn spot_a_usable_hit_without_a_candidate_is_not_saved() {
        let material = with_a_work(
            vec![
                name_on_line(0, TermKind::FullName, "a"),
                name_on_line(1, TermKind::FullName, "b"),
            ],
            Vec::new(),
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Insert { found: 0 }];
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(is_usable(hits[1], hits, works, true));
            assert(supports(hits[1], false, "b"@, members));
            assert(!is_listed(f, false, "b"@));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(written(c[0]) == Some(0int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(!every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!candidates_follow_the_rules(hits, works, members, true, f));
            assert(changes_follow_the_candidate_rules(rows, f, c));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: CAND-3 alone is broken: "a" was found by its full name, but the evidence is its
    /// family name.
    #[test]
    fn spot_evidence_that_is_not_the_strongest_is_not_saved() {
        let material = with_a_work(
            vec![
                name_on_line(0, TermKind::FamilyName, "a"),
                name_on_line(1, TermKind::FullName, "a"),
            ],
            Vec::new(),
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Insert { found: 0 }];
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(is_usable(hits[1], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(supports(hits[1], f[0].group, f[0].subject@, members));
            assert(written(c[0]) == Some(0int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(!the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!candidates_follow_the_rules(hits, works, members, true, f));
            assert(changes_follow_the_candidate_rules(rows, f, c));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: CAND-5 alone is broken: "a" is a candidate twice.
    #[test]
    fn spot_a_candidate_listed_twice_is_not_saved() {
        let material = with_a_work(vec![name_on_line(0, TermKind::FullName, "a")], Vec::new());
        let found: Vec<Candidate> = vec![pick(false, "a", 0), pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![
            CandidateChange::Insert { found: 0 },
            CandidateChange::Insert { found: 1 },
        ];
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(f[0].subject@ == f[1].subject@);
            assert(written(c[0]) == Some(0int));
            assert(written(c[1]) == Some(1int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(!no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!candidates_follow_the_rules(hits, works, members, true, f));
            assert(changes_follow_the_candidate_rules(rows, f, c));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: CAND-4 alone is broken: a person judged the row of "a", and it is updated.
    #[test]
    fn spot_a_change_to_a_judged_row_is_not_saved() {
        let material = with_a_work(
            vec![name_on_line(0, TermKind::FullName, "a")],
            vec![judged_row(false, "a")],
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Update { row: 0, found: 0 }];
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(c[0] == (CandidateChange::Update { row: 0, found: 0 }));
            assert(written(c[0]) == Some(0int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(!judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!changes_follow_the_candidate_rules(rows, f, c));
            assert(candidates_follow_the_rules(hits, works, members, true, f));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: only the fit of each change is broken: "a" already has a row, and is inserted.
    #[test]
    fn spot_an_insert_of_a_saved_pair_is_not_saved() {
        let material = with_a_work(
            vec![name_on_line(0, TermKind::FullName, "a")],
            vec![unjudged_row(false, "a")],
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Insert { found: 0 }];
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(same_pair(rows[0], f[0]));
            assert(c[0] == (CandidateChange::Insert { found: 0 }));
            assert(written(c[0]) == Some(0int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(!each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!changes_follow_the_candidate_rules(rows, f, c));
            assert(candidates_follow_the_rules(hits, works, members, true, f));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: only the fit of each change is broken: the row of "b", no longer found, is
    /// overwritten with "a".
    #[test]
    fn spot_an_update_of_another_characters_row_is_not_saved() {
        let material = with_a_work(
            vec![name_on_line(0, TermKind::FullName, "a")],
            vec![unjudged_row(false, "b")],
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Update { row: 0, found: 0 }];
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(!same_pair(rows[0], f[0]));
            assert(c[0] == (CandidateChange::Update { row: 0, found: 0 }));
            assert(written(c[0]) == Some(0int));
            assert(touched(c[0]) == Some(0int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(!each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!changes_follow_the_candidate_rules(rows, f, c));
            assert(candidates_follow_the_rules(hits, works, members, true, f));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: only the saving of every candidate is broken: "a" has no row, and no change writes
    /// it.
    #[test]
    fn spot_a_candidate_that_is_not_written_is_not_saved() {
        let material = with_a_work(vec![name_on_line(0, TermKind::FullName, "a")], Vec::new());
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = Vec::new();
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(!every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!changes_follow_the_candidate_rules(rows, f, c));
            assert(candidates_follow_the_rules(hits, works, members, true, f));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: only the deleting of stale rows is broken: "b" is no longer found, no person
    /// judged it, and its row stays.
    #[test]
    fn spot_a_stale_row_that_stays_is_not_saved() {
        let material = with_a_work(
            vec![name_on_line(0, TermKind::FullName, "a")],
            vec![unjudged_row(false, "b")],
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Insert { found: 0 }];
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(!same_pair(rows[0], f[0]));
            assert(written(c[0]) == Some(0int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(!every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(!changes_follow_the_candidate_rules(rows, f, c));
            assert(candidates_follow_the_rules(hits, works, members, true, f));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: only the rule against changing twice is broken: "a" is inserted twice.
    #[test]
    fn spot_a_candidate_inserted_twice_is_not_saved() {
        let material = with_a_work(vec![name_on_line(0, TermKind::FullName, "a")], Vec::new());
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![
            CandidateChange::Insert { found: 0 },
            CandidateChange::Insert { found: 0 },
        ];
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(written(c[0]) == Some(0int));
            assert(written(c[1]) == Some(0int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(!nothing_is_changed_twice(c));

            assert(!changes_follow_the_candidate_rules(rows, f, c));
            assert(candidates_follow_the_rules(hits, works, members, true, f));
            assert(!what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(!its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_spot: every rule holds, and the commit is a success. The name of group "g" makes the
    /// group and its member "m" candidates; "c" was found by its full name and, more weakly, by its
    /// family name; "x" was found only within a longer word. The judged rows of "g" and of "y", no
    /// longer found, are left alone; "m" is updated, "c" inserted, and "z", no longer found,
    /// deleted.
    #[test]
    fn spot_a_group_and_every_kind_of_change_are_saved() {
        let mut inside_a_word = name_on_line(3, TermKind::Alias, "x");
        inside_a_word.on_boundary = false;
        inside_a_word.latin = true;
        let material = Material {
            has_work: true,
            made_from: "v1".to_string(),
            hits: vec![
                name_on_line(0, TermKind::FamilyName, "c"),
                name_on_line(1, TermKind::Group, "g"),
                name_on_line(2, TermKind::FullName, "c"),
                inside_a_word,
            ],
            work_names: vec![Span { field: Field::ProductName, line: 4, start: 0, end: 6 }],
            members: vec![Member { group: "g".to_string(), character: "m".to_string() }],
            stored: vec![
                judged_row(true, "g"),
                unjudged_row(false, "m"),
                unjudged_row(false, "z"),
                judged_row(false, "y"),
            ],
        };
        let found: Vec<Candidate> = vec![
            pick(true, "g", 1),
            pick(false, "m", 1),
            pick(false, "c", 2),
        ];
        let changes: Vec<CandidateChange> = vec![
            CandidateChange::Update { row: 1, found: 1 },
            CandidateChange::Insert { found: 2 },
            CandidateChange::Delete { row: 2 },
        ];
        proof {
            reveal_strlit("c");
            reveal_strlit("g");
            reveal_strlit("m");
            reveal_strlit("x");
            reveal_strlit("y");
            reveal_strlit("z");
            assert("c"@[0] == 'c' && "g"@[0] == 'g' && "m"@[0] == 'm');
            assert("x"@[0] == 'x' && "y"@[0] == 'y' && "z"@[0] == 'z');
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(is_usable(hits[1], hits, works, true));
            assert(is_usable(hits[2], hits, works, true));
            assert(!is_usable(hits[3], hits, works, true));
            assert(members[0].group@ == "g"@ && members[0].character@ == "m"@);
            assert(is_member(members, "g"@, "m"@));
            assert(f[0].subject@ == "g"@ && f[1].subject@ == "m"@ && f[2].subject@ == "c"@);
            assert(is_listed(f, true, "g"@));
            assert(is_listed(f, false, "m"@));
            assert(is_listed(f, false, "c"@));
            assert(same_pair(rows[0], f[0]) && same_pair(rows[1], f[1]));
            assert(written(c[0]) == Some(1int) && touched(c[0]) == Some(1int));
            assert(written(c[1]) == Some(2int));
            assert(touched(c[2]) == Some(2int));

            assert(every_candidate_has_a_usable_hit(hits, works, members, true, f));
            assert(every_usable_hit_has_its_candidates(hits, works, members, true, f));
            assert(the_evidence_is_the_strongest(hits, works, members, true, f));
            assert(no_pair_is_listed_twice(f));
            assert(judged_rows_are_left_alone(rows, c));
            assert(each_change_fits_the_rows(rows, f, c));
            assert(every_candidate_is_saved(rows, f, c));
            assert(every_stale_row_is_deleted(rows, f, c));
            assert(nothing_is_changed_twice(c));

            assert(candidates_follow_the_rules(hits, works, members, true, f));
            assert(changes_follow_the_candidate_rules(rows, f, c));
            assert(what_is_saved_follows_the_candidate_rules(material, f, c));
            only_what_the_rules_allow_is_a_success(material, f, c);
            assert(its_commit_is_a_success(material, f, c));
        }
    }

    /// pdd_refute: a name found only within a longer word does not make a candidate.
    #[cfg(pdd_refute = "unusable_hit_makes_a_candidate")]
    #[test]
    fn refute_unusable_hit_makes_a_candidate() {
        let mut inside_a_word = name_on_line(1, TermKind::FullName, "b");
        inside_a_word.on_boundary = false;
        inside_a_word.span.end = 2;
        let material = with_a_work(
            vec![name_on_line(0, TermKind::FullName, "a"), inside_a_word],
            Vec::new(),
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0), pick(false, "b", 1)];
        let changes: Vec<CandidateChange> = vec![
            CandidateChange::Insert { found: 0 },
            CandidateChange::Insert { found: 1 },
        ];
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(!is_usable(hits[1], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(f[1].hit == 1);
            assert(written(c[0]) == Some(0int));
            assert(written(c[1]) == Some(1int));

            assert(what_is_saved_follows_the_candidate_rules(material, f, c));
        }
    }

    /// pdd_refute: a found name may not be left out of the candidates.
    #[cfg(pdd_refute = "found_name_may_be_left_out")]
    #[test]
    fn refute_found_name_may_be_left_out() {
        let material = with_a_work(
            vec![
                name_on_line(0, TermKind::FullName, "a"),
                name_on_line(1, TermKind::FullName, "b"),
            ],
            Vec::new(),
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Insert { found: 0 }];
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(is_usable(hits[1], hits, works, true));
            assert(supports(hits[1], false, "b"@, members));
            assert(!is_listed(f, false, "b"@));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(written(c[0]) == Some(0int));

            assert(what_is_saved_follows_the_candidate_rules(material, f, c));
        }
    }

    /// pdd_refute: a family name is not the evidence when the full name was found.
    #[cfg(pdd_refute = "weaker_evidence_is_chosen")]
    #[test]
    fn refute_weaker_evidence_is_chosen() {
        let material = with_a_work(
            vec![
                name_on_line(0, TermKind::FamilyName, "a"),
                name_on_line(1, TermKind::FullName, "a"),
            ],
            Vec::new(),
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Insert { found: 0 }];
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(is_usable(hits[1], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(supports(hits[1], f[0].group, f[0].subject@, members));
            assert(written(c[0]) == Some(0int));

            assert(what_is_saved_follows_the_candidate_rules(material, f, c));
        }
    }

    /// pdd_refute: a row that a person judged is not updated.
    #[cfg(pdd_refute = "judged_row_is_updated")]
    #[test]
    fn refute_judged_row_is_updated() {
        let material = with_a_work(
            vec![name_on_line(0, TermKind::FullName, "a")],
            vec![judged_row(false, "a")],
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Update { row: 0, found: 0 }];
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(c[0] == (CandidateChange::Update { row: 0, found: 0 }));
            assert(written(c[0]) == Some(0int));

            assert(what_is_saved_follows_the_candidate_rules(material, f, c));
        }
    }

    /// pdd_refute: a row no longer found does not stay when no person judged it.
    #[cfg(pdd_refute = "stale_row_stays")]
    #[test]
    fn refute_stale_row_stays() {
        let material = with_a_work(
            vec![name_on_line(0, TermKind::FullName, "a")],
            vec![unjudged_row(false, "b")],
        );
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![CandidateChange::Insert { found: 0 }];
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] != "b"@[0]);
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(!same_pair(rows[0], f[0]));
            assert(written(c[0]) == Some(0int));

            assert(what_is_saved_follows_the_candidate_rules(material, f, c));
        }
    }

    /// pdd_refute: one candidate is not inserted twice.
    #[cfg(pdd_refute = "candidate_is_inserted_twice")]
    #[test]
    fn refute_candidate_is_inserted_twice() {
        let material = with_a_work(vec![name_on_line(0, TermKind::FullName, "a")], Vec::new());
        let found: Vec<Candidate> = vec![pick(false, "a", 0)];
        let changes: Vec<CandidateChange> = vec![
            CandidateChange::Insert { found: 0 },
            CandidateChange::Insert { found: 0 },
        ];
        proof {
            let (hits, works, members) = (material.hits@, material.work_names@, material.members@);
            let (rows, f, c) = (material.stored@, found@, changes@);
            assert(is_usable(hits[0], hits, works, true));
            assert(f[0].subject@ == "a"@);
            assert(is_listed(f, false, "a"@));
            assert(written(c[0]) == Some(0int));
            assert(written(c[1]) == Some(0int));

            assert(what_is_saved_follows_the_candidate_rules(material, f, c));
        }
    }

    } // verus!
}
