//! Which characters and groups a product's text makes candidates (plans/m3-candidates.md).

// The planned signatures take `&Vec`, as the rest of the verified code does.
#![allow(clippy::ptr_arg)]

use vstd::prelude::*;

verus! {

/// What kind of name a term is. The order is from the strongest evidence to the weakest.
#[verifier::external_derive]
#[derive(Clone, Copy)]
pub enum TermKind {
    FullName,
    Alias,
    GivenName,
    FamilyName,
    Group,
}

/// Which text of the product.
#[verifier::external_derive]
#[derive(Clone, Copy)]
pub enum Field {
    ProductName,
    Detail,
}

/// A place in one line of one text. `start` and `end` count the characters of the normalized line,
/// which has no white space; `end` is the position after the last one.
#[verifier::external_derive]
#[derive(Clone, Copy)]
pub struct Span {
    pub field: Field,
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

/// One occurrence of a registered name in the product's text.
pub struct Hit {
    /// The registered name that was found, as saved with the candidate. No rule reads it.
    pub term: String,
    pub span: Span,
    pub kind: TermKind,
    /// The character's ID, or the group's when `kind` is `Group`.
    pub subject: String,
    /// Both ends are at the ends of words, judged on the line before its white space was removed.
    /// For a Latin term: neither neighbour is a Latin letter or a digit (kana, kanji and symbols
    /// are not). For any other: each end is a boundary of Sudachi's short units, or was next to
    /// white space or the end of the line.
    pub on_boundary: bool,
    /// The term has Latin letters or digits and no kana or kanji; punctuation may be in it.
    pub latin: bool,
}

/// One character of one group.
pub struct Member {
    pub group: String,
    pub character: String,
}

/// A character or a group to judge, and the occurrence that says why.
pub struct Candidate {
    pub group: bool,
    pub subject: String,
    /// The position of the evidence among the hits.
    pub hit: usize,
}

/// A candidate saved before.
pub struct StoredCandidate {
    pub group: bool,
    pub subject: String,
    /// A person confirmed or rejected it.
    pub judged: bool,
}

/// One write to the saved candidates of a product.
#[verifier::external_derive]
#[derive(Clone, Copy)]
pub enum CandidateChange {
    Insert { found: usize },
    Update { row: usize, found: usize },
    Delete { row: usize },
}

/// A term this long or shorter counts only as a word of its own.
pub open spec fn longest_term_needing_boundary() -> int {
    3
}

/// Without a work, a shorter full name is not looked for.
pub open spec fn shortest_name_without_a_work() -> int {
    3
}

pub open spec fn length_of(span: Span) -> int {
    span.end - span.start
}

/// `inner` lies within `outer` on the same line, and is shorter.
pub open spec fn strictly_inside(inner: Span, outer: Span) -> bool {
    &&& inner.field == outer.field
    &&& inner.line == outer.line
    &&& outer.start <= inner.start
    &&& inner.end <= outer.end
    &&& length_of(inner) < length_of(outer)
}

/// 短い語と英数字の語は、前後が単語の区切りのときだけ一致とする。
pub open spec fn stands_as_a_word(hit: Hit) -> bool {
    hit.on_boundary || (!hit.latin && length_of(hit.span) > longest_term_needing_boundary())
}

pub open spec fn inside_a_longer_name(hit: Hit, hits: Seq<Hit>) -> bool {
    exists|i: int|
        0 <= i < hits.len() && stands_as_a_word(#[trigger] hits[i]) && strictly_inside(
            hit.span,
            hits[i].span,
        )
}

pub open spec fn part_of_a_work_name(hit: Hit, work_names: Seq<Span>) -> bool {
    exists|i: int|
        0 <= i < work_names.len() && strictly_inside(hit.span, #[trigger] work_names[i])
}

/// The occurrence counts. A product with a work drops a part of the work's own name; one without
/// counts full names of three characters or more only.
pub open spec fn is_usable(
    hit: Hit,
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    has_work: bool,
) -> bool {
    &&& stands_as_a_word(hit)
    &&& !inside_a_longer_name(hit, hits)
    &&& if has_work {
        !part_of_a_work_name(hit, work_names)
    } else {
        hit.kind == TermKind::FullName && length_of(hit.span) >= shortest_name_without_a_work()
    }
}

/// The character `character` is in the group `group`.
pub open spec fn is_member(members: Seq<Member>, group: Seq<char>, character: Seq<char>) -> bool {
    exists|m: int|
        0 <= m < members.len() && (#[trigger] members[m]).group@ == group && members[m].character@
            == character
}

/// The occurrence is a reason to judge this character (or group): its own name, or for a
/// character the name of a group it is in.
pub open spec fn supports(
    hit: Hit,
    group: bool,
    subject: Seq<char>,
    members: Seq<Member>,
) -> bool {
    if group {
        hit.kind == TermKind::Group && hit.subject@ == subject
    } else if hit.kind == TermKind::Group {
        is_member(members, hit.subject@, subject)
    } else {
        hit.subject@ == subject
    }
}

pub open spec fn kind_rank(kind: TermKind) -> int {
    match kind {
        TermKind::FullName => 0,
        TermKind::Alias => 1,
        TermKind::GivenName => 2,
        TermKind::FamilyName => 3,
        TermKind::Group => 4,
    }
}

/// Lower is stronger: the kind of name first, then the product's name before its detail.
pub open spec fn strength(hit: Hit) -> int {
    2 * kind_rank(hit.kind) + match hit.span.field {
        Field::ProductName => 0int,
        Field::Detail => 1int,
    }
}

/// Every span starts no later than it ends.
pub open spec fn every_span_is_in_order(hits: Seq<Hit>, work_names: Seq<Span>) -> bool {
    &&& forall|i: int|
        0 <= i < hits.len() ==> (#[trigger] hits[i]).span.start <= hits[i].span.end
    &&& forall|i: int|
        0 <= i < work_names.len() ==> (#[trigger] work_names[i]).start <= work_names[i].end
}

/// CAND-1: 候補の根拠は、範囲の決まりに合う一致だけ。
pub open spec fn every_candidate_has_a_usable_hit(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
) -> bool {
    forall|c: int|
        0 <= c < found.len() ==> {
            let h = (#[trigger] found[c]).hit as int;
            &&& 0 <= h < hits.len()
            &&& is_usable(hits[h], hits, work_names, has_work)
            &&& supports(hits[h], found[c].group, found[c].subject@, members)
        }
}

/// The pair is among the candidates.
pub open spec fn is_listed(found: Seq<Candidate>, group: bool, subject: Seq<char>) -> bool {
    exists|c: int|
        0 <= c < found.len() && (#[trigger] found[c]).group == group && found[c].subject@
            == subject
}

/// CAND-2: 範囲の決まりに合う一致が指すものは、すべて候補になる。
pub open spec fn every_usable_hit_has_its_candidates(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
) -> bool {
    forall|h: int, group: bool, subject: Seq<char>|
        0 <= h < hits.len() && is_usable(hits[h], hits, work_names, has_work) && #[trigger] supports(
            hits[h],
            group,
            subject,
            members,
        ) ==> is_listed(found, group, subject)
}

/// CAND-3: 根拠は、そのキャラクターか団体を指す一致のうち、最も強いもの。
pub open spec fn the_evidence_is_the_strongest(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
) -> bool {
    forall|c: int, h: int|
        0 <= c < found.len() && 0 <= h < hits.len() && is_usable(
            #[trigger] hits[h],
            hits,
            work_names,
            has_work,
        ) && supports(hits[h], (#[trigger] found[c]).group, found[c].subject@, members) ==> strength(
            hits[found[c].hit as int],
        ) <= strength(hits[h])
}

/// CAND-5: 同じキャラクターか団体の候補は1件。
pub open spec fn no_pair_is_listed_twice(found: Seq<Candidate>) -> bool {
    forall|i: int, j: int|
        0 <= i < found.len() && 0 <= j < found.len() && (#[trigger] found[i]).group == (
        #[trigger] found[j]).group && found[i].subject@ == found[j].subject@ ==> i == j
}

/// All of the rules for the candidates of one product.
pub open spec fn candidates_follow_the_rules(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
) -> bool {
    &&& every_candidate_has_a_usable_hit(hits, work_names, members, has_work, found)
    &&& every_usable_hit_has_its_candidates(hits, work_names, members, has_work, found)
    &&& the_evidence_is_the_strongest(hits, work_names, members, has_work, found)
    &&& no_pair_is_listed_twice(found)
}

/// The candidates of a product: each character and group once, with its strongest evidence.
// TRUSTED: planning stub. The body is written and proven after the spec is approved.
#[verifier::external_body]
// The stub reads no argument. Removed with the stub.
#[allow(unused_variables)]
pub fn select_candidates(
    hits: &Vec<Hit>,
    work_names: &Vec<Span>,
    members: &Vec<Member>,
    has_work: bool,
) -> (found: Vec<Candidate>)
    requires
        // Each span starts no later than it ends.
        every_span_is_in_order(hits@, work_names@),
    ensures
        // 候補の根拠は、範囲の決まりに合う一致だけ
        every_candidate_has_a_usable_hit(hits@, work_names@, members@, has_work, found@),
        // 範囲の決まりに合う一致が指すものは、すべて候補になる
        every_usable_hit_has_its_candidates(hits@, work_names@, members@, has_work, found@),
        // 根拠は、そのキャラクターか団体を指す一致のうち、最も強いもの
        the_evidence_is_the_strongest(hits@, work_names@, members@, has_work, found@),
        // 同じキャラクターか団体の候補は1件
        no_pair_is_listed_twice(found@),
{
    unimplemented!()
}

/// The saved row and the candidate are the same character or group.
pub open spec fn same_pair(row: StoredCandidate, candidate: Candidate) -> bool {
    row.group == candidate.group && row.subject@ == candidate.subject@
}

/// The database keeps one row for each pair.
pub open spec fn no_two_stored_rows_share_a_pair(stored: Seq<StoredCandidate>) -> bool {
    forall|i: int, j: int|
        0 <= i < stored.len() && 0 <= j < stored.len() && (#[trigger] stored[i]).group == (
        #[trigger] stored[j]).group && stored[i].subject@ == stored[j].subject@ ==> i == j
}

/// CAND-4: 人が判定した行は、変えも消しもしない。
pub open spec fn judged_rows_are_left_alone(
    stored: Seq<StoredCandidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> match #[trigger] changes[c] {
            CandidateChange::Insert { .. } => true,
            CandidateChange::Update { row, .. } => row < stored.len() && !stored[row as int].judged,
            CandidateChange::Delete { row } => row < stored.len() && !stored[row as int].judged,
        }
}

/// The candidate that a change writes, and the row it touches.
pub open spec fn written(change: CandidateChange) -> Option<int> {
    match change {
        CandidateChange::Insert { found } => Some(found as int),
        CandidateChange::Update { found, .. } => Some(found as int),
        CandidateChange::Delete { .. } => None,
    }
}

pub open spec fn touched(change: CandidateChange) -> Option<int> {
    match change {
        CandidateChange::Insert { .. } => None,
        CandidateChange::Update { row, .. } => Some(row as int),
        CandidateChange::Delete { row } => Some(row as int),
    }
}

/// Each change is one the rows and the candidates call for: a new pair is inserted, a saved pair
/// is updated, a pair no longer found is deleted.
pub open spec fn each_change_fits_the_rows(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> match #[trigger] changes[c] {
            CandidateChange::Insert { found: f } => f < found.len() && forall|r: int|
                0 <= r < stored.len() ==> !same_pair(#[trigger] stored[r], found[f as int]),
            CandidateChange::Update { row, found: f } => row < stored.len() && f < found.len()
                && same_pair(stored[row as int], found[f as int]),
            CandidateChange::Delete { row } => row < stored.len() && forall|f: int|
                0 <= f < found.len() ==> !same_pair(stored[row as int], #[trigger] found[f]),
        }
}

/// Every candidate is written, unless a person already judged its row.
pub open spec fn every_candidate_is_saved(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|f: int|
        0 <= f < found.len() ==> (exists|c: int|
            0 <= c < changes.len() && written(#[trigger] changes[c]) == Some(f)) || (exists|r: int|
            0 <= r < stored.len() && (#[trigger] stored[r]).judged && same_pair(
                stored[r],
                #[trigger] found[f],
            ))
}

/// Every row no person judged, and no longer found, is deleted.
pub open spec fn every_stale_row_is_deleted(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|r: int|
        0 <= r < stored.len() && !(#[trigger] stored[r]).judged && (forall|f: int|
            0 <= f < found.len() ==> !same_pair(stored[r], #[trigger] found[f])) ==> exists|c: int|
            0 <= c < changes.len() && touched(#[trigger] changes[c]) == Some(r)
}

/// No row and no candidate is in two changes.
pub open spec fn nothing_is_changed_twice(changes: Seq<CandidateChange>) -> bool {
    forall|i: int, j: int|
        0 <= i < changes.len() && 0 <= j < changes.len() && ((touched(#[trigger] changes[i])
            is Some && touched(changes[i]) == touched(#[trigger] changes[j])) || (written(
            changes[i],
        ) is Some && written(changes[i]) == written(changes[j]))) ==> i == j
}

/// All of the rules for bringing the saved rows up to the candidates.
pub open spec fn changes_follow_the_candidate_rules(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    &&& judged_rows_are_left_alone(stored, changes)
    &&& each_change_fits_the_rows(stored, found, changes)
    &&& every_candidate_is_saved(stored, found, changes)
    &&& every_stale_row_is_deleted(stored, found, changes)
    &&& nothing_is_changed_twice(changes)
}

/// The writes that bring the saved candidates up to the new ones.
// TRUSTED: planning stub. The body is written and proven after the spec is approved.
#[verifier::external_body]
// The stub reads no argument. Removed with the stub.
#[allow(unused_variables)]
pub fn plan_candidate_changes(stored: &Vec<StoredCandidate>, found: &Vec<Candidate>) -> (changes:
    Vec<CandidateChange>)
    requires
        // The database keeps one row for each pair.
        no_two_stored_rows_share_a_pair(stored@),
        // The new candidates hold each pair once.
        no_pair_is_listed_twice(found@),
    ensures
        // 人が判定した行は、変えも消しもしない
        judged_rows_are_left_alone(stored@, changes@),
        // 同じキャラクターか団体の候補は1件
        each_change_fits_the_rows(stored@, found@, changes@),
        // Note: a new candidate is written, a stale row is deleted, and neither twice.
        every_candidate_is_saved(stored@, found@, changes@),
        every_stale_row_is_deleted(stored@, found@, changes@),
        nothing_is_changed_twice(changes@),
{
    unimplemented!()
}

} // verus!

#[cfg(test)]
// The assertions compare exec values the way the verifier takes them.
#[allow(clippy::bool_comparison, clippy::cmp_owned, clippy::len_zero)]
mod spots {
    use super::*;
    #[allow(unused_imports)]
    use vstd::pervasive::runtime_assert;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    fn sp(field: Field, line: usize, start: usize, end: usize) -> (s: Span)
        ensures
            s == (Span { field, line, start, end }),
    {
        Span { field, line, start, end }
    }

    fn hit(span: Span, kind: TermKind, subject: &str, on_boundary: bool, latin: bool) -> (h: Hit)
        ensures
            h.span == span,
            h.kind == kind,
            h.subject@ == subject@,
            h.on_boundary == on_boundary,
            h.latin == latin,
    {
        Hit { term: subject.to_string(), span, kind, subject: subject.to_string(), on_boundary, latin }
    }

    fn member(group: &str, character: &str) -> (m: Member)
        ensures
            m.group@ == group@,
            m.character@ == character@,
    {
        Member { group: group.to_string(), character: character.to_string() }
    }

    fn found_one(group: bool, subject: &str, hit: usize) -> (c: Candidate)
        ensures
            c.group == group,
            c.subject@ == subject@,
            c.hit == hit,
    {
        Candidate { group, subject: subject.to_string(), hit }
    }

    fn saved(group: bool, subject: &str, judged: bool) -> (s: StoredCandidate)
        ensures
            s.group == group,
            s.subject@ == subject@,
            s.judged == judged,
    {
        StoredCandidate { group, subject: subject.to_string(), judged }
    }

    /// pdd_spot: a full name in the product name makes its character a candidate, with that hit as evidence.
    #[test]
    fn spot_a_full_name_is_a_candidate() {
        proof {
                reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(found[0].group == false);
        runtime_assert(found[0].subject == "a".to_string());
        runtime_assert(found[0].hit == 0);
    }

    /// pdd_refute: the full name is not dropped.
    #[cfg(pdd_refute = "a_full_name_is_dropped")]
    #[test]
    fn refute_a_full_name_is_dropped() {
        proof {
                reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 0);
    }

    /// pdd_spot: without a work only a full name of 3 or more characters counts: not an alias, given name, family name, group (nor its members) or a 2-character full name.
    #[test]
    fn spot_without_a_work_only_long_full_names() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
                reveal_strlit("d");
                reveal_strlit("e");
                reveal_strlit("f");
                reveal_strlit("g");
                reveal_strlit("m");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false),
            hit(sp(Field::ProductName, 0, 4, 8), TermKind::GivenName, "b", true, false),
            hit(sp(Field::ProductName, 0, 8, 12), TermKind::FamilyName, "c", true, false),
            hit(sp(Field::ProductName, 0, 12, 16), TermKind::Group, "g", true, false),
            hit(sp(Field::ProductName, 0, 16, 18), TermKind::FullName, "d", true, false),
            hit(sp(Field::ProductName, 0, 18, 21), TermKind::FullName, "e", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = vec![member("g", "m")];
        let found = select_candidates(&hits, &work_names, &members, false);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            assert("e"@[0] == 'e');
            assert("f"@[0] == 'f');
            assert("g"@[0] == 'g');
            assert("m"@[0] == 'm');
            assert(!is_usable(hits@[0], hits@, work_names@, false));
            assert(!is_usable(hits@[1], hits@, work_names@, false));
            assert(!is_usable(hits@[2], hits@, work_names@, false));
            assert(!is_usable(hits@[3], hits@, work_names@, false));
            assert(!is_usable(hits@[4], hits@, work_names@, false));
            assert(is_usable(hits@[5], hits@, work_names@, false));
            assert(supports(hits@[5], false, "e"@, members@));
            assert(is_listed(found@, false, "e"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(found[0].group == false);
        runtime_assert(found[0].subject == "e".to_string());
        runtime_assert(found[0].hit == 5);
    }

    /// pdd_refute: a given name, group or 2-character name is not picked without a work.
    #[cfg(pdd_refute = "without_a_work_a_given_name_counts")]
    #[test]
    fn refute_without_a_work_a_given_name_counts() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
                reveal_strlit("d");
                reveal_strlit("e");
                reveal_strlit("f");
                reveal_strlit("g");
                reveal_strlit("m");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false),
            hit(sp(Field::ProductName, 0, 4, 8), TermKind::GivenName, "b", true, false),
            hit(sp(Field::ProductName, 0, 8, 12), TermKind::FamilyName, "c", true, false),
            hit(sp(Field::ProductName, 0, 12, 16), TermKind::Group, "g", true, false),
            hit(sp(Field::ProductName, 0, 16, 18), TermKind::FullName, "d", true, false),
            hit(sp(Field::ProductName, 0, 18, 21), TermKind::FullName, "e", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = vec![member("g", "m")];
        let found = select_candidates(&hits, &work_names, &members, false);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            assert("e"@[0] == 'e');
            assert("f"@[0] == 'f');
            assert("g"@[0] == 'g');
            assert("m"@[0] == 'm');
            assert(!is_usable(hits@[0], hits@, work_names@, false));
            assert(!is_usable(hits@[1], hits@, work_names@, false));
            assert(!is_usable(hits@[2], hits@, work_names@, false));
            assert(!is_usable(hits@[3], hits@, work_names@, false));
            assert(!is_usable(hits@[4], hits@, work_names@, false));
            assert(is_usable(hits@[5], hits@, work_names@, false));
            assert(supports(hits@[5], false, "e"@, members@));
            assert(is_listed(found@, false, "e"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() > 1);
    }

    /// pdd_spot: a term of 3 characters or fewer counts only on word boundaries; one of 4 characters counts without.
    #[test]
    fn spot_a_short_term_needs_word_boundaries() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 3), TermKind::GivenName, "a", false, false),
            hit(sp(Field::ProductName, 0, 5, 8), TermKind::GivenName, "b", true, false),
            hit(sp(Field::ProductName, 0, 10, 14), TermKind::GivenName, "c", false, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "c"@, members@));
            assert(is_listed(found@, false, "c"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
        runtime_assert((found[0].hit == 1 && found[1].hit == 2) || (found[0].hit == 2 && found[1].hit == 1));
        runtime_assert(!found[0].group && !found[1].group);
    }

    /// pdd_refute: the 3-character name inside a word is not a candidate.
    #[cfg(pdd_refute = "a_short_term_inside_a_word_counts")]
    #[test]
    fn refute_a_short_term_inside_a_word_counts() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 3), TermKind::GivenName, "a", false, false),
            hit(sp(Field::ProductName, 0, 5, 8), TermKind::GivenName, "b", true, false),
            hit(sp(Field::ProductName, 0, 10, 14), TermKind::GivenName, "c", false, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "c"@, members@));
            assert(is_listed(found@, false, "c"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 3);
    }

    /// pdd_spot: a Latin term inside a longer run of letters is not a match, however long it is.
    #[test]
    fn spot_a_latin_term_always_needs_boundaries() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 8), TermKind::FullName, "a", false, true),
            hit(sp(Field::ProductName, 0, 10, 18), TermKind::FullName, "b", true, true),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(found[0].group == false);
        runtime_assert(found[0].subject == "b".to_string());
        runtime_assert(found[0].hit == 1);
    }

    /// pdd_refute: the long Latin term inside a word is not a candidate.
    #[cfg(pdd_refute = "a_long_latin_term_inside_a_word_counts")]
    #[test]
    fn refute_a_long_latin_term_inside_a_word_counts() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 8), TermKind::FullName, "a", false, true),
            hit(sp(Field::ProductName, 0, 10, 18), TermKind::FullName, "b", true, true),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
    }

    /// pdd_spot: another character's name wholly inside a longer matched name is dropped.
    #[test]
    fn spot_a_match_inside_a_longer_one_is_dropped() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 2, 5), TermKind::GivenName, "b", true, false),
            hit(sp(Field::ProductName, 0, 0, 5), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(stands_as_a_word(hits@[1]) && strictly_inside(hits@[0].span, hits@[1].span));
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(found[0].group == false);
        runtime_assert(found[0].subject == "a".to_string());
        runtime_assert(found[0].hit == 1);
    }

    /// pdd_refute: the contained name is not also a candidate.
    #[cfg(pdd_refute = "a_match_inside_a_longer_one_counts")]
    #[test]
    fn refute_a_match_inside_a_longer_one_counts() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 2, 5), TermKind::GivenName, "b", true, false),
            hit(sp(Field::ProductName, 0, 0, 5), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(stands_as_a_word(hits@[1]) && strictly_inside(hits@[0].span, hits@[1].span));
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
    }

    /// pdd_spot: two characters matched at the same place with the same length are both candidates.
    #[test]
    fn spot_the_same_span_keeps_everyone() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "b", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
        runtime_assert((found[0].hit == 0 && found[1].hit == 1) || (found[0].hit == 1 && found[1].hit == 0));
    }

    /// pdd_refute: one of two namesakes is not thrown away.
    #[cfg(pdd_refute = "the_same_span_keeps_one")]
    #[test]
    fn refute_the_same_span_keeps_one() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "b", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
    }

    /// pdd_spot: a partly overlapping match, and one at the same positions of another line or text, are kept.
    #[test]
    fn spot_only_containment_in_the_same_line_drops() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
                reveal_strlit("d");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 5), TermKind::FullName, "a", true, false),
            hit(sp(Field::ProductName, 0, 3, 7), TermKind::FullName, "b", true, false),
            hit(sp(Field::ProductName, 1, 1, 4), TermKind::FullName, "c", true, false),
            hit(sp(Field::Detail, 0, 1, 4), TermKind::FullName, "d", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "c"@, members@));
            assert(is_listed(found@, false, "c"@));
            assert(is_usable(hits@[3], hits@, work_names@, true));
            assert(supports(hits@[3], false, "d"@, members@));
            assert(is_listed(found@, false, "d"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
            if found@.len() > 3 { assert(0 <= found@[3].hit < hits@.len()); }
            if found@.len() > 4 { assert(0 <= found@[4].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 4);
    }

    /// pdd_refute: matches in other lines are not dropped by a longer one.
    #[cfg(pdd_refute = "another_line_is_shadowed")]
    #[test]
    fn refute_another_line_is_shadowed() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
                reveal_strlit("d");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 5), TermKind::FullName, "a", true, false),
            hit(sp(Field::ProductName, 0, 3, 7), TermKind::FullName, "b", true, false),
            hit(sp(Field::ProductName, 1, 1, 4), TermKind::FullName, "c", true, false),
            hit(sp(Field::Detail, 0, 1, 4), TermKind::FullName, "d", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "c"@, members@));
            assert(is_listed(found@, false, "c"@));
            assert(is_usable(hits@[3], hits@, work_names@, true));
            assert(supports(hits@[3], false, "d"@, members@));
            assert(is_listed(found@, false, "d"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
            if found@.len() > 3 { assert(0 <= found@[3].hit < hits@.len()); }
            if found@.len() > 4 { assert(0 <= found@[4].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
    }

    /// pdd_spot: with a work, a match strictly inside an occurrence of the work name is dropped; one as long as the work name, or outside it, is kept.
    #[test]
    fn spot_a_part_of_the_work_name_is_dropped() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
            hit(sp(Field::ProductName, 0, 20, 25), TermKind::FullName, "b", true, false),
            hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "c", true, false),
        ];
        let work_names: Vec<Span> = vec![sp(Field::ProductName, 0, 0, 9), sp(Field::ProductName, 0, 20, 25)];
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert(strictly_inside(hits@[0].span, work_names@[0]));
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "c"@, members@));
            assert(is_listed(found@, false, "c"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
        runtime_assert((found[0].hit == 1 && found[1].hit == 2) || (found[0].hit == 2 && found[1].hit == 1));
    }

    /// pdd_refute: the name that is part of the work name is not a candidate.
    #[cfg(pdd_refute = "a_part_of_the_work_name_counts")]
    #[test]
    fn refute_a_part_of_the_work_name_counts() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
            hit(sp(Field::ProductName, 0, 20, 25), TermKind::FullName, "b", true, false),
            hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "c", true, false),
        ];
        let work_names: Vec<Span> = vec![sp(Field::ProductName, 0, 0, 9), sp(Field::ProductName, 0, 20, 25)];
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert(strictly_inside(hits@[0].span, work_names@[0]));
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "c"@, members@));
            assert(is_listed(found@, false, "c"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 3);
    }

    /// pdd_spot: without a work, a full name inside a work name is still a candidate.
    #[test]
    fn spot_without_a_work_work_names_drop_nothing() {
        proof {
                reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = vec![sp(Field::ProductName, 0, 0, 9)];
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, false);
        proof {
            assert("a"@[0] == 'a');
            assert(is_usable(hits@[0], hits@, work_names@, false));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(found[0].group == false);
        runtime_assert(found[0].subject == "a".to_string());
        runtime_assert(found[0].hit == 0);
    }

    /// pdd_refute: the exclusion by work name is not applied without a work.
    #[cfg(pdd_refute = "without_a_work_work_names_drop")]
    #[test]
    fn refute_without_a_work_work_names_drop() {
        proof {
                reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = vec![sp(Field::ProductName, 0, 0, 9)];
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, false);
        proof {
            assert("a"@[0] == 'a');
            assert(is_usable(hits@[0], hits@, work_names@, false));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 0);
    }

    /// pdd_spot: a group name makes the group and each of its members candidates, on that hit; members of other groups are not.
    #[test]
    fn spot_a_group_brings_its_members() {
        proof {
                reveal_strlit("g");
                reveal_strlit("h");
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 6), TermKind::Group, "g", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = vec![member("g", "a"), member("h", "c"), member("g", "b")];
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("g"@[0] == 'g');
            assert("h"@[0] == 'h');
            assert(members@[0].group@ == "g"@ && members@[2].group@ == "g"@);
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], true, "g"@, members@));
            assert(is_listed(found@, true, "g"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
            if found@.len() > 3 { assert(0 <= found@[3].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 3);
        runtime_assert(found[0].hit == 0 && found[1].hit == 0 && found[2].hit == 0);
        let g = "g".to_string();
        let a = "a".to_string();
        let b = "b".to_string();
        runtime_assert((found[0].group && found[0].subject == g) || (found[1].group && found[1].subject == g)
            || (found[2].group && found[2].subject == g));
        runtime_assert((!found[0].group && found[0].subject == a) || (!found[1].group && found[1].subject == a)
            || (!found[2].group && found[2].subject == a));
        runtime_assert((!found[0].group && found[0].subject == b) || (!found[1].group && found[1].subject == b)
            || (!found[2].group && found[2].subject == b));
    }

    /// pdd_refute: the group alone is not the whole answer.
    #[cfg(pdd_refute = "a_group_brings_no_members")]
    #[test]
    fn refute_a_group_brings_no_members() {
        proof {
                reveal_strlit("g");
                reveal_strlit("h");
                reveal_strlit("a");
                reveal_strlit("b");
                reveal_strlit("c");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 6), TermKind::Group, "g", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = vec![member("g", "a"), member("h", "c"), member("g", "b")];
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("g"@[0] == 'g');
            assert("h"@[0] == 'h');
            assert(members@[0].group@ == "g"@ && members@[2].group@ == "g"@);
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], true, "g"@, members@));
            assert(is_listed(found@, true, "g"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
            if found@.len() > 3 { assert(0 <= found@[3].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
    }

    /// pdd_spot: one candidate per character: a full name beats a given name and the group, even from the detail text.
    #[test]
    fn spot_the_strongest_hit_is_the_evidence() {
        proof {
                reveal_strlit("g");
                reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 6), TermKind::Group, "g", true, false),
            hit(sp(Field::ProductName, 0, 8, 12), TermKind::GivenName, "a", true, false),
            hit(sp(Field::Detail, 0, 0, 8), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = vec![member("g", "a")];
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("g"@[0] == 'g');
            assert(members@[0].group@ == "g"@);
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], true, "g"@, members@));
            assert(is_listed(found@, true, "g"@));
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
        let a = "a".to_string();
        let g = "g".to_string();
        runtime_assert((!found[0].group && found[0].subject == a && found[0].hit == 2
            && found[1].group && found[1].subject == g && found[1].hit == 0)
            || (!found[1].group && found[1].subject == a && found[1].hit == 2
            && found[0].group && found[0].subject == g && found[0].hit == 0));
    }

    /// pdd_refute: a character does not get one candidate per hit.
    #[cfg(pdd_refute = "a_weaker_hit_is_kept_too")]
    #[test]
    fn refute_a_weaker_hit_is_kept_too() {
        proof {
                reveal_strlit("g");
                reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 6), TermKind::Group, "g", true, false),
            hit(sp(Field::ProductName, 0, 8, 12), TermKind::GivenName, "a", true, false),
            hit(sp(Field::Detail, 0, 0, 8), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = vec![member("g", "a")];
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("g"@[0] == 'g');
            assert(members@[0].group@ == "g"@);
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], true, "g"@, members@));
            assert(is_listed(found@, true, "g"@));
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() > 2);
    }

    /// pdd_spot: between two hits of the same kind, the one in the product name is the evidence.
    #[test]
    fn spot_the_product_name_beats_the_detail() {
        proof {
                reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false),
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(found[0].group == false);
        runtime_assert(found[0].subject == "a".to_string());
        runtime_assert(found[0].hit == 1);
    }

    /// pdd_refute: the hit in the detail text is not the evidence.
    #[cfg(pdd_refute = "the_detail_beats_the_product_name")]
    #[test]
    fn refute_the_detail_beats_the_product_name() {
        proof {
                reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false),
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::<Span>::new();
        let members: Vec<Member> = Vec::<Member>::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(found[0].hit == 0);
    }

    /// pdd_spot: a judged row is neither updated, deleted nor inserted again, whether or not it is found again.
    #[test]
    fn spot_judged_rows_are_never_written() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
        }
        let stored: Vec<StoredCandidate> = vec![saved(false, "a", true), saved(false, "b", true)];
        let found: Vec<Candidate> = vec![found_one(false, "a", 0)];
        let changes = plan_candidate_changes(&stored, &found);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(same_pair(stored@[0], found@[0]));
            if changes@.len() > 0 { let c = changes@[0]; assert(stored@[0].judged && stored@[1].judged); }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_refute: the judged rows are not touched.
    #[cfg(pdd_refute = "a_judged_row_is_written")]
    #[test]
    fn refute_a_judged_row_is_written() {
        proof {
                reveal_strlit("a");
                reveal_strlit("b");
        }
        let stored: Vec<StoredCandidate> = vec![saved(false, "a", true), saved(false, "b", true)];
        let found: Vec<Candidate> = vec![found_one(false, "a", 0)];
        let changes = plan_candidate_changes(&stored, &found);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(same_pair(stored@[0], found@[0]));
            if changes@.len() > 0 { let c = changes@[0]; assert(stored@[0].judged && stored@[1].judged); }
        }
        runtime_assert(changes.len() > 0);
    }

    /// pdd_spot: an unjudged row found again is updated from that candidate.
    #[test]
    fn spot_an_unjudged_row_found_again_is_updated() {
        proof {
                reveal_strlit("a");
        }
        let stored: Vec<StoredCandidate> = vec![saved(false, "a", false)];
        let found: Vec<Candidate> = vec![found_one(false, "a", 0)];
        let changes = plan_candidate_changes(&stored, &found);
        proof {
            assert("a"@[0] == 'a');
            assert(same_pair(stored@[0], found@[0]));
            assert(exists|c: int| 0 <= c < changes@.len() && written(#[trigger] changes@[c]) == Some(0int));
            if changes@.len() > 1 { let a = changes@[0]; let b = changes@[1]; assert(touched(a) == Some(0int) && touched(b) == Some(0int)); }
            if changes@.len() > 0 { let a = changes@[0]; assert(touched(a) == Some(0int)); }
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            CandidateChange::Update { row, found } => runtime_assert(row == 0 && found == 0),
            _ => runtime_assert(false),
        }
    }

    /// pdd_refute: a saved pair is not inserted a second time.
    #[cfg(pdd_refute = "a_saved_pair_is_inserted_again")]
    #[test]
    fn refute_a_saved_pair_is_inserted_again() {
        proof {
                reveal_strlit("a");
        }
        let stored: Vec<StoredCandidate> = vec![saved(false, "a", false)];
        let found: Vec<Candidate> = vec![found_one(false, "a", 0)];
        let changes = plan_candidate_changes(&stored, &found);
        proof {
            assert("a"@[0] == 'a');
            assert(same_pair(stored@[0], found@[0]));
            assert(exists|c: int| 0 <= c < changes@.len() && written(#[trigger] changes@[c]) == Some(0int));
            if changes@.len() > 1 { let a = changes@[0]; let b = changes@[1]; assert(touched(a) == Some(0int) && touched(b) == Some(0int)); }
            if changes@.len() > 0 { let a = changes@[0]; assert(touched(a) == Some(0int)); }
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            CandidateChange::Insert { .. } => {},
            _ => runtime_assert(false),
        }
    }

    /// pdd_spot: a new candidate is inserted and an unjudged row that is no longer found is deleted; a character and a group with one ID differ.
    #[test]
    fn spot_an_unjudged_row_not_found_is_deleted() {
        proof {
                reveal_strlit("a");
        }
        let stored: Vec<StoredCandidate> = vec![saved(false, "a", false)];
        let found: Vec<Candidate> = vec![found_one(true, "a", 0)];
        let changes = plan_candidate_changes(&stored, &found);
        proof {
            assert("a"@[0] == 'a');
            assert(!same_pair(stored@[0], found@[0]));
            assert(exists|c: int| 0 <= c < changes@.len() && written(#[trigger] changes@[c]) == Some(0int));
            assert(exists|c: int| 0 <= c < changes@.len() && touched(#[trigger] changes@[c]) == Some(0int));
            if changes@.len() > 0 { let a = changes@[0]; assert(written(a) is Some || touched(a) is Some); }
            if changes@.len() > 1 { let b = changes@[1]; assert(written(b) is Some || touched(b) is Some); }
            if changes@.len() > 2 { let c = changes@[2]; assert(written(c) == Some(0int) || touched(c) == Some(0int)); }
        }
        runtime_assert(changes.len() == 2);
        let first_inserts = match changes[0] {
            CandidateChange::Insert { found } => found == 0,
            _ => false,
        };
        let first_deletes = match changes[0] {
            CandidateChange::Delete { row } => row == 0,
            _ => false,
        };
        let second_inserts = match changes[1] {
            CandidateChange::Insert { found } => found == 0,
            _ => false,
        };
        let second_deletes = match changes[1] {
            CandidateChange::Delete { row } => row == 0,
            _ => false,
        };
        runtime_assert((first_inserts && second_deletes) || (first_deletes && second_inserts));
    }

    /// pdd_refute: a group candidate does not update the character row with the same ID.
    #[cfg(pdd_refute = "a_group_updates_a_character_row")]
    #[test]
    fn refute_a_group_updates_a_character_row() {
        proof {
                reveal_strlit("a");
        }
        let stored: Vec<StoredCandidate> = vec![saved(false, "a", false)];
        let found: Vec<Candidate> = vec![found_one(true, "a", 0)];
        let changes = plan_candidate_changes(&stored, &found);
        proof {
            assert("a"@[0] == 'a');
            assert(!same_pair(stored@[0], found@[0]));
            assert(exists|c: int| 0 <= c < changes@.len() && written(#[trigger] changes@[c]) == Some(0int));
            assert(exists|c: int| 0 <= c < changes@.len() && touched(#[trigger] changes@[c]) == Some(0int));
            if changes@.len() > 0 { let a = changes@[0]; assert(written(a) is Some || touched(a) is Some); }
            if changes@.len() > 1 { let b = changes@[1]; assert(written(b) is Some || touched(b) is Some); }
            if changes@.len() > 2 { let c = changes@[2]; assert(written(c) == Some(0int) || touched(c) == Some(0int)); }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_spot: a longer match that does not count for its word boundaries does not drop a shorter match inside it.
    #[test]
    fn spot_a_match_rejected_at_a_boundary_shadows_nothing() {
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 8), TermKind::FullName, "a", false, true),
            hit(sp(Field::ProductName, 0, 2, 6), TermKind::FullName, "b", true, true),
        ];
        let work_names: Vec<Span> = Vec::new();
        let members: Vec<Member> = Vec::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(!found[0].group);
        runtime_assert(found[0].subject == "b".to_string());
        runtime_assert(found[0].hit == 1);
    }

    /// pdd_refute: the shorter match is not dropped by a rejected longer one.
    #[cfg(pdd_refute = "a_rejected_match_shadows")]
    #[test]
    fn refute_a_rejected_match_shadows() {
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 8), TermKind::FullName, "a", false, true),
            hit(sp(Field::ProductName, 0, 2, 6), TermKind::FullName, "b", true, true),
        ];
        let work_names: Vec<Span> = Vec::new();
        let members: Vec<Member> = Vec::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(!is_usable(hits@[0], hits@, work_names@, true));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 0);
    }

    /// pdd_spot: the evidence is chosen by kind: an alias over a given name over a family name, even from the detail text.
    #[test]
    fn spot_an_alias_beats_a_given_name_beats_a_family_name() {
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FamilyName, "a", true, false),
            hit(sp(Field::ProductName, 0, 4, 8), TermKind::GivenName, "a", true, false),
            hit(sp(Field::Detail, 0, 0, 4), TermKind::Alias, "a", true, false),
            hit(sp(Field::ProductName, 0, 8, 12), TermKind::FamilyName, "b", true, false),
            hit(sp(Field::Detail, 0, 4, 8), TermKind::GivenName, "b", true, false),
        ];
        let work_names: Vec<Span> = Vec::new();
        let members: Vec<Member> = Vec::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[4], hits@, work_names@, true));
            assert(supports(hits@[4], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            assert(is_usable(hits@[3], hits@, work_names@, true));
            assert(supports(hits@[3], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
        let a = "a".to_string();
        let b = "b".to_string();
        runtime_assert((found[0].subject == a && found[0].hit == 2 && found[1].subject == b && found[1].hit == 4)
            || (found[1].subject == a && found[1].hit == 2 && found[0].subject == b && found[0].hit == 4));
    }

    /// pdd_refute: a weaker kind in the product name is not the evidence.
    #[cfg(pdd_refute = "the_product_name_beats_the_kind")]
    #[test]
    fn refute_the_product_name_beats_the_kind() {
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::FamilyName, "a", true, false),
            hit(sp(Field::ProductName, 0, 4, 8), TermKind::GivenName, "a", true, false),
            hit(sp(Field::Detail, 0, 0, 4), TermKind::Alias, "a", true, false),
            hit(sp(Field::ProductName, 0, 8, 12), TermKind::FamilyName, "b", true, false),
            hit(sp(Field::Detail, 0, 4, 8), TermKind::GivenName, "b", true, false),
        ];
        let work_names: Vec<Span> = Vec::new();
        let members: Vec<Member> = Vec::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(is_usable(hits@[2], hits@, work_names@, true));
            assert(supports(hits@[2], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[4], hits@, work_names@, true));
            assert(supports(hits@[4], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            assert(is_usable(hits@[3], hits@, work_names@, true));
            assert(supports(hits@[3], false, "b"@, members@));
            assert(is_listed(found@, false, "b"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
            if found@.len() > 2 { assert(0 <= found@[2].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 2);
        runtime_assert(found[0].hit == 0 || found[0].hit == 1 || found[0].hit == 3);
    }

    /// pdd_spot: a full name found only in the detail beats an alias found in the product name.
    #[test]
    fn spot_a_full_name_in_the_detail_beats_an_alias_in_the_name() {
        proof {
            reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false),
            hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::new();
        let members: Vec<Member> = Vec::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(!found[0].group);
        runtime_assert(found[0].subject == "a".to_string());
        runtime_assert(found[0].hit == 1);
    }

    /// pdd_refute: the alias in the product name is not the evidence.
    #[cfg(pdd_refute = "an_alias_in_the_name_beats_a_full_name")]
    #[test]
    fn refute_an_alias_in_the_name_beats_a_full_name() {
        proof {
            reveal_strlit("a");
        }
        let hits = vec![
            hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false),
            hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false),
        ];
        let work_names: Vec<Span> = Vec::new();
        let members: Vec<Member> = Vec::new();
        let found = select_candidates(&hits, &work_names, &members, true);
        proof {
            assert("a"@[0] == 'a');
            assert(is_usable(hits@[1], hits@, work_names@, true));
            assert(supports(hits@[1], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            assert(is_usable(hits@[0], hits@, work_names@, true));
            assert(supports(hits@[0], false, "a"@, members@));
            assert(is_listed(found@, false, "a"@));
            if found@.len() > 0 { assert(0 <= found@[0].hit < hits@.len()); }
            if found@.len() > 1 { assert(0 <= found@[1].hit < hits@.len()); }
        }
        runtime_assert(found.len() == 1);
        runtime_assert(found[0].hit == 0);
    }

    } // verus!
}
