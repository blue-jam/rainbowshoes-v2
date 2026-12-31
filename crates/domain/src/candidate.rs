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

/// The candidates hold the pair, with evidence at least as strong as the occurrence `h`.
pub open spec fn is_covered(
    hits: Seq<Hit>,
    found: Seq<Candidate>,
    h: int,
    group: bool,
    subject: Seq<char>,
) -> bool {
    exists|c: int|
        0 <= c < found.len() && (#[trigger] found[c]).group == group && found[c].subject@ == subject
            && strength(hits[found[c].hit as int]) <= strength(hits[h])
}

/// Every pair that was covered still is.
pub open spec fn covered_pairs_stay_covered(
    hits: Seq<Hit>,
    before: Seq<Candidate>,
    after: Seq<Candidate>,
) -> bool {
    forall|h: int, group: bool, subject: Seq<char>| #[trigger]
        is_covered(hits, before, h, group, subject) ==> is_covered(hits, after, h, group, subject)
}

/// The occurrences before `end` that count have their pairs covered.
pub open spec fn usable_hits_before_are_covered(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
    end: int,
) -> bool {
    forall|h: int, group: bool, subject: Seq<char>|
        0 <= h < end && is_usable(hits[h], hits, work_names, has_work) && #[trigger] supports(
            hits[h],
            group,
            subject,
            members,
        ) ==> is_covered(hits, found, h, group, subject)
}

/// The occurrence is one of the hits, counts, and points at the pair.
pub open spec fn is_evidence_for(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    h: int,
    group: bool,
    subject: Seq<char>,
) -> bool {
    &&& 0 <= h < hits.len()
    &&& is_usable(hits[h], hits, work_names, has_work)
    &&& supports(hits[h], group, subject, members)
}

pub open spec fn is_the_strength_of(strength_found: usize, hit: Hit) -> bool {
    strength_found == strength(hit)
}

pub open spec fn says_whether_it_is_strictly_inside(
    answer: bool,
    inner: Span,
    outer: Span,
) -> bool {
    answer == strictly_inside(inner, outer)
}

pub open spec fn says_whether_it_stands_as_a_word(answer: bool, hit: Hit) -> bool {
    answer == stands_as_a_word(hit)
}

pub open spec fn says_whether_it_is_usable(
    answer: bool,
    hit: Hit,
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    has_work: bool,
) -> bool {
    answer == is_usable(hit, hits, work_names, has_work)
}

/// The span starts no later than it ends.
pub open spec fn is_in_order(span: Span) -> bool {
    span.start <= span.end
}

/// Smaller is stronger, as `strength` says.
fn strength_of(hit: &Hit) -> (found: usize)
    ensures
        is_the_strength_of(found, *hit),
{
    let kind = match hit.kind {
        TermKind::FullName => 0,
        TermKind::Alias => 1,
        TermKind::GivenName => 2,
        TermKind::FamilyName => 3,
        TermKind::Group => 4,
    };
    let field = match hit.span.field {
        Field::ProductName => 0,
        Field::Detail => 1,
    };
    2 * kind + field
}

fn lies_strictly_inside(inner: &Span, outer: &Span) -> (answer: bool)
    requires
        is_in_order(*inner),
        is_in_order(*outer),
    ensures
        says_whether_it_is_strictly_inside(answer, *inner, *outer),
{
    let same_field = matches!(inner.field, Field::ProductName) == matches!(
        outer.field,
        Field::ProductName
    );
    same_field && inner.line == outer.line && outer.start <= inner.start && inner.end <= outer.end
        && inner.end - inner.start < outer.end - outer.start
}

fn is_a_word(hit: &Hit) -> (answer: bool)
    requires
        is_in_order(hit.span),
    ensures
        says_whether_it_stands_as_a_word(answer, *hit),
{
    hit.on_boundary || (!hit.latin && hit.span.end - hit.span.start > 3)
}

/// Whether the occurrence counts. What reads only the occurrence itself comes first: a text can
/// have thousands of them, and the rest compares it with every other.
fn counts(hit: &Hit, hits: &Vec<Hit>, work_names: &Vec<Span>, has_work: bool) -> (answer: bool)
    requires
        every_span_is_in_order(hits@, work_names@),
        is_in_order(hit.span),
    ensures
        says_whether_it_is_usable(answer, *hit, hits@, work_names@, has_work),
{
    if !is_a_word(hit) {
        return false;
    }
    if has_work {
        let mut w: usize = 0;
        while w < work_names.len()
            invariant
                w <= work_names.len(),
                has_work,
                every_span_is_in_order(hits@, work_names@),
                is_in_order(hit.span),
                forall|i: int|
                    0 <= i < w ==> !strictly_inside(hit.span, #[trigger] work_names@[i]),
            decreases work_names.len() - w,
        {
            if lies_strictly_inside(&hit.span, &work_names[w]) {
                assert(part_of_a_work_name(*hit, work_names@));
                return false;
            }
            w += 1;
        }
    } else {
        let full_name = matches!(hit.kind, TermKind::FullName);
        if !full_name || hit.span.end - hit.span.start < 3 {
            return false;
        }
    }
    let mut i: usize = 0;
    while i < hits.len()
        invariant
            i <= hits.len(),
            every_span_is_in_order(hits@, work_names@),
            is_in_order(hit.span),
            forall|k: int|
                0 <= k < i ==> !(stands_as_a_word(#[trigger] hits@[k]) && strictly_inside(
                    hit.span,
                    hits@[k].span,
                )),
        decreases hits.len() - i,
    {
        if lies_strictly_inside(&hit.span, &hits[i].span) && is_a_word(&hits[i]) {
            assert(inside_a_longer_name(*hit, hits@));
            return false;
        }
        i += 1;
    }
    true
}

/// Adds the pair, or gives the one already there this evidence if it is stronger.
fn offer(
    found: &mut Vec<Candidate>,
    hits: &Vec<Hit>,
    h: usize,
    group: bool,
    subject: &String,
    Ghost(rules): Ghost<(Seq<Span>, Seq<Member>, bool)>,
)
    requires
        is_evidence_for(hits@, rules.0, rules.1, rules.2, h as int, group, subject@),
        every_candidate_has_a_usable_hit(hits@, rules.0, rules.1, rules.2, old(found)@),
        no_pair_is_listed_twice(old(found)@),
    ensures
        every_candidate_has_a_usable_hit(hits@, rules.0, rules.1, rules.2, final(found)@),
        no_pair_is_listed_twice(final(found)@),
        is_covered(hits@, final(found)@, h as int, group, subject@),
        covered_pairs_stay_covered(hits@, old(found)@, final(found)@),
{
    let ghost before = found@;
    let mut c: usize = 0;
    while c < found.len()
        invariant
            c <= found.len(),
            found@ == before,
            h < hits.len(),
            is_evidence_for(hits@, rules.0, rules.1, rules.2, h as int, group, subject@),
            every_candidate_has_a_usable_hit(hits@, rules.0, rules.1, rules.2, before),
            no_pair_is_listed_twice(before),
            before == old(found)@,
            forall|k: int|
                0 <= k < c ==> !((#[trigger] before[k]).group == group && before[k].subject@
                    == subject@),
        decreases found.len() - c,
    {
        if found[c].group == group && found[c].subject.as_str() == subject.as_str() {
            assert(0 <= before[c as int].hit < hits@.len());
            if strength_of(&hits[h]) < strength_of(&hits[found[c].hit]) {
                let stronger = Candidate { group, subject: subject.clone(), hit: h };
                found.set(c, stronger);
                proof {
                    assert forall|h2: int, g: bool, s: Seq<char>| #[trigger]
                        is_covered(hits@, before, h2, g, s) implies is_covered(
                        hits@,
                        found@,
                        h2,
                        g,
                        s,
                    ) by {
                        let k = choose|k: int|
                            0 <= k < before.len() && (#[trigger] before[k]).group == g
                                && before[k].subject@ == s && strength(hits@[before[k].hit as int])
                                <= strength(hits@[h2]);
                        assert(found@[k].group == g && found@[k].subject@ == s);
                    }
                }
            }
            assert(found@[c as int].group == group && found@[c as int].subject@ == subject@);
            return;
        }
        c += 1;
    }
    found.push(Candidate { group, subject: subject.clone(), hit: h });
    proof {
        let last = before.len() as int;
        assert(found@[last].group == group && found@[last].subject@ == subject@);
        assert forall|h2: int, g: bool, s: Seq<char>| #[trigger]
            is_covered(hits@, before, h2, g, s) implies is_covered(hits@, found@, h2, g, s) by {
            let k = choose|k: int|
                0 <= k < before.len() && (#[trigger] before[k]).group == g && before[k].subject@
                    == s && strength(hits@[before[k].hit as int]) <= strength(hits@[h2]);
            assert(found@[k] == before[k]);
        }
    }
}

/// The candidates of a product: each character and group once, with its strongest evidence.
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
    let mut found: Vec<Candidate> = Vec::new();
    let mut h: usize = 0;
    while h < hits.len()
        invariant
            h <= hits.len(),
            every_span_is_in_order(hits@, work_names@),
            every_candidate_has_a_usable_hit(hits@, work_names@, members@, has_work, found@),
            no_pair_is_listed_twice(found@),
            usable_hits_before_are_covered(
                hits@,
                work_names@,
                members@,
                has_work,
                found@,
                h as int,
            ),
        decreases hits.len() - h,
    {
        let hit = &hits[h];
        if counts(hit, hits, work_names, has_work) {
            let is_group = matches!(hit.kind, TermKind::Group);
            offer(
                &mut found,
                hits,
                h,
                is_group,
                &hit.subject,
                Ghost((work_names@, members@, has_work)),
            );
            if is_group {
                let mut m: usize = 0;
                while m < members.len()
                    invariant
                        m <= members.len(),
                        h < hits.len(),
                        *hit == hits@[h as int],
                        hit.kind == TermKind::Group,
                        is_usable(*hit, hits@, work_names@, has_work),
                        every_candidate_has_a_usable_hit(
                            hits@,
                            work_names@,
                            members@,
                            has_work,
                            found@,
                        ),
                        no_pair_is_listed_twice(found@),
                        usable_hits_before_are_covered(
                            hits@,
                            work_names@,
                            members@,
                            has_work,
                            found@,
                            h as int,
                        ),
                        is_covered(hits@, found@, h as int, true, hit.subject@),
                        forall|k: int|
                            0 <= k < m && (#[trigger] members@[k]).group@ == hit.subject@
                                ==> is_covered(
                                hits@,
                                found@,
                                h as int,
                                false,
                                members@[k].character@,
                            ),
                    decreases members.len() - m,
                {
                    if members[m].group.as_str() == hit.subject.as_str() {
                        assert(is_member(members@, hit.subject@, members@[m as int].character@));
                        offer(
                            &mut found,
                            hits,
                            h,
                            false,
                            &members[m].character,
                            Ghost((work_names@, members@, has_work)),
                        );
                    }
                    m += 1;
                }
            }
        }
        h += 1;
    }
    proof {
        assert forall|k: int, group: bool, subject: Seq<char>|
            0 <= k < hits@.len() && is_usable(hits@[k], hits@, work_names@, has_work)
                && #[trigger] supports(hits@[k], group, subject, members@) implies is_listed(
            found@,
            group,
            subject,
        ) by {
            assert(is_covered(hits@, found@, k, group, subject));
        }
        assert forall|c: int, k: int|
            0 <= c < found@.len() && 0 <= k < hits@.len() && is_usable(
                #[trigger] hits@[k],
                hits@,
                work_names@,
                has_work,
            ) && supports(
                hits@[k],
                (#[trigger] found@[c]).group,
                found@[c].subject@,
                members@,
            ) implies strength(hits@[found@[c].hit as int]) <= strength(hits@[k]) by {
            assert(is_covered(hits@, found@, k, found@[c].group, found@[c].subject@));
        }
    }
    found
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

/// The candidate is in a change, or a person judged the row of its pair.
pub open spec fn is_saved_or_judged(
    stored: Seq<StoredCandidate>,
    candidate: Candidate,
    changes: Seq<CandidateChange>,
    f: int,
) -> bool {
    (exists|c: int| 0 <= c < changes.len() && written(#[trigger] changes[c]) == Some(f)) || (
    exists|r: int|
        0 <= r < stored.len() && (#[trigger] stored[r]).judged && same_pair(stored[r], candidate))
}

/// Every candidate is written, unless a person already judged its row.
pub open spec fn every_candidate_is_saved(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|f: int|
        0 <= f < found.len() ==> is_saved_or_judged(stored, #[trigger] found[f], changes, f)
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

/// `every_candidate_is_saved` for the candidates before `end`.
pub open spec fn candidates_before_are_saved(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
    end: int,
) -> bool {
    forall|f: int| 0 <= f < end ==> is_saved_or_judged(stored, #[trigger] found[f], changes, f)
}

/// Every change so far writes a candidate before `end`.
pub open spec fn only_candidates_before_are_written(
    changes: Seq<CandidateChange>,
    end: int,
) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> written(#[trigger] changes[c]) is Some && written(changes[c])->0
            < end
}

/// Every deletion so far is of a row before `end`.
pub open spec fn only_rows_before_are_deleted(changes: Seq<CandidateChange>, end: int) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> match #[trigger] changes[c] {
            CandidateChange::Delete { row } => row < end,
            _ => true,
        }
}

/// `every_stale_row_is_deleted` for the rows before `end`.
pub open spec fn stale_rows_before_are_deleted(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
    end: int,
) -> bool {
    forall|r: int|
        0 <= r < end && !(#[trigger] stored[r]).judged && (forall|f: int|
            0 <= f < found.len() ==> !same_pair(stored[r], #[trigger] found[f])) ==> exists|c: int|
            0 <= c < changes.len() && touched(#[trigger] changes[c]) == Some(r)
}

/// The row found is the pair's, or no row is.
pub open spec fn is_the_row_of(
    row: Option<usize>,
    stored: Seq<StoredCandidate>,
    candidate: Candidate,
) -> bool {
    match row {
        Some(r) => r < stored.len() && same_pair(stored[r as int], candidate),
        None => forall|r: int|
            0 <= r < stored.len() ==> !same_pair(#[trigger] stored[r], candidate),
    }
}

pub open spec fn says_whether_it_is_still_found(
    answer: bool,
    row: StoredCandidate,
    found: Seq<Candidate>,
) -> bool {
    answer == exists|f: int| 0 <= f < found.len() && same_pair(row, #[trigger] found[f])
}

fn row_of(stored: &Vec<StoredCandidate>, candidate: &Candidate) -> (row: Option<usize>)
    ensures
        is_the_row_of(row, stored@, *candidate),
{
    let mut r: usize = 0;
    while r < stored.len()
        invariant
            r <= stored.len(),
            forall|k: int| 0 <= k < r ==> !same_pair(#[trigger] stored@[k], *candidate),
        decreases stored.len() - r,
    {
        if stored[r].group == candidate.group && stored[r].subject.as_str()
            == candidate.subject.as_str() {
            return Some(r);
        }
        r += 1;
    }
    None
}

fn is_still_found(row: &StoredCandidate, found: &Vec<Candidate>) -> (answer: bool)
    ensures
        says_whether_it_is_still_found(answer, *row, found@),
{
    let mut f: usize = 0;
    while f < found.len()
        invariant
            f <= found.len(),
            forall|k: int| 0 <= k < f ==> !same_pair(*row, #[trigger] found@[k]),
        decreases found.len() - f,
    {
        if row.group == found[f].group && row.subject.as_str() == found[f].subject.as_str() {
            assert(same_pair(*row, found@[f as int]));
            return true;
        }
        f += 1;
    }
    false
}

/// The writes that bring the saved candidates up to the new ones.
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
    let mut changes: Vec<CandidateChange> = Vec::new();
    let mut f: usize = 0;
    while f < found.len()
        invariant
            f <= found.len(),
            no_two_stored_rows_share_a_pair(stored@),
            no_pair_is_listed_twice(found@),
            judged_rows_are_left_alone(stored@, changes@),
            each_change_fits_the_rows(stored@, found@, changes@),
            nothing_is_changed_twice(changes@),
            only_candidates_before_are_written(changes@, f as int),
            candidates_before_are_saved(stored@, found@, changes@, f as int),
        decreases found.len() - f,
    {
        let ghost before = changes@;
        match row_of(stored, &found[f]) {
            None => {
                changes.push(CandidateChange::Insert { found: f });
                assert(written(changes@[before.len() as int]) == Some(f as int));
            },
            Some(row) => {
                if !stored[row].judged {
                    changes.push(CandidateChange::Update { row, found: f });
                    assert(written(changes@[before.len() as int]) == Some(f as int));
                }
            },
        }
        proof {
            assert forall|k: int| 0 <= k < before.len() implies #[trigger] changes@[k]
                == before[k] by {}
            assert(nothing_is_changed_twice(changes@)) by {
                assert forall|i: int, j: int|
                    0 <= i < changes@.len() && 0 <= j < changes@.len() && ((touched(
                        #[trigger] changes@[i],
                    ) is Some && touched(changes@[i]) == touched(#[trigger] changes@[j])) || (
                    written(changes@[i]) is Some && written(changes@[i]) == written(
                        changes@[j],
                    ))) implies i == j by {
                    // Two updates of one row write candidates of one pair, so the same candidate.
                    assert(0 <= i < before.len() ==> written(before[i])->0 < f);
                    assert(0 <= j < before.len() ==> written(before[j])->0 < f);
                }
            }
            assert(candidates_before_are_saved(stored@, found@, changes@, f + 1)) by {
                assert forall|k: int| 0 <= k < f + 1 implies is_saved_or_judged(
                    stored@,
                    #[trigger] found@[k],
                    changes@,
                    k,
                ) by {
                    if k < f {
                        assert(is_saved_or_judged(stored@, found@[k], before, k));
                        if exists|c: int|
                            0 <= c < before.len() && written(#[trigger] before[c]) == Some(k) {
                            let c = choose|c: int|
                                0 <= c < before.len() && written(#[trigger] before[c]) == Some(k);
                            assert(written(changes@[c]) == Some(k));
                        }
                    }
                }
            }
        }
        f += 1;
    }
    let mut r: usize = 0;
    while r < stored.len()
        invariant
            r <= stored.len(),
            judged_rows_are_left_alone(stored@, changes@),
            each_change_fits_the_rows(stored@, found@, changes@),
            nothing_is_changed_twice(changes@),
            only_rows_before_are_deleted(changes@, r as int),
            candidates_before_are_saved(stored@, found@, changes@, found@.len() as int),
            stale_rows_before_are_deleted(stored@, found@, changes@, r as int),
        decreases stored.len() - r,
    {
        let ghost before = changes@;
        if !stored[r].judged && !is_still_found(&stored[r], found) {
            changes.push(CandidateChange::Delete { row: r });
            assert(touched(changes@[before.len() as int]) == Some(r as int));
        }
        proof {
            assert forall|k: int| 0 <= k < before.len() implies #[trigger] changes@[k]
                == before[k] by {}
            assert(candidates_before_are_saved(stored@, found@, changes@, found@.len() as int)) by {
                assert forall|k: int| 0 <= k < found@.len() implies is_saved_or_judged(
                    stored@,
                    #[trigger] found@[k],
                    changes@,
                    k,
                ) by {
                    if exists|c: int|
                        0 <= c < before.len() && written(#[trigger] before[c]) == Some(k) {
                        let c = choose|c: int|
                            0 <= c < before.len() && written(#[trigger] before[c]) == Some(k);
                        assert(written(changes@[c]) == Some(k));
                    }
                }
            }
            assert forall|k: int|
                0 <= k < r + 1 && !(#[trigger] stored@[k]).judged && (forall|f: int|
                    0 <= f < found@.len() ==> !same_pair(
                        stored@[k],
                        #[trigger] found@[f],
                    )) implies exists|c: int|
                0 <= c < changes@.len() && touched(#[trigger] changes@[c]) == Some(k) by {
                if k < r {
                    let c = choose|c: int|
                        0 <= c < before.len() && touched(#[trigger] before[c]) == Some(k);
                    assert(touched(changes@[c]) == Some(k));
                }
            }
        }
        r += 1;
    }
    changes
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


    /// pdd_spot: spans that start before or at their end are in order, zero-length ones and empty lists too.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_spans_in_order_hold() {
        let ok = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let empty = hit(sp(Field::ProductName, 0, 4, 4), TermKind::FullName, "a", true, false);
        let bad = hit(sp(Field::ProductName, 0, 5, 4), TermKind::FullName, "a", true, false);
        let ok_name = sp(Field::ProductName, 0, 0, 4);
        let empty_name = sp(Field::Detail, 1, 0, 0);
        let bad_name = sp(Field::ProductName, 0, 5, 4);
        proof {
            assert(every_span_is_in_order(Seq::empty(), Seq::empty()));
            assert(every_span_is_in_order(seq![empty], Seq::empty()));
            assert(every_span_is_in_order(Seq::empty(), seq![empty_name]));
            assert(every_span_is_in_order(seq![ok, empty], seq![empty_name, ok_name]));
        }
    }

    /// pdd_spot: one span that ends before it starts is enough, first or last, among the hits or the work names.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_reversed_span_is_out_of_order() {
        let ok = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let empty = hit(sp(Field::ProductName, 0, 4, 4), TermKind::FullName, "a", true, false);
        let bad = hit(sp(Field::ProductName, 0, 5, 4), TermKind::FullName, "a", true, false);
        let ok_name = sp(Field::ProductName, 0, 0, 4);
        let empty_name = sp(Field::Detail, 1, 0, 0);
        let bad_name = sp(Field::ProductName, 0, 5, 4);
        proof {
            let hits = seq![bad, ok];
            assert(hits[0] == bad);
            assert(!every_span_is_in_order(hits, seq![ok_name]));
            let hits = seq![ok, empty, bad];
            assert(hits[2] == bad);
            assert(!every_span_is_in_order(hits, Seq::empty()));
            let names = seq![bad_name, ok_name];
            assert(names[0] == bad_name);
            assert(!every_span_is_in_order(seq![ok], names));
            let names = seq![ok_name, bad_name];
            assert(names[1] == bad_name);
            assert(!every_span_is_in_order(seq![ok], names));
            assert(!every_span_is_in_order(Seq::empty(), names));
        }
    }

    /// pdd_refute: a reversed work name is not in order.
    #[cfg(pdd_refute = "a_reversed_work_name_is_in_order")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_reversed_work_name_is_in_order() {
        let ok = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let empty = hit(sp(Field::ProductName, 0, 4, 4), TermKind::FullName, "a", true, false);
        let bad = hit(sp(Field::ProductName, 0, 5, 4), TermKind::FullName, "a", true, false);
        let ok_name = sp(Field::ProductName, 0, 0, 4);
        let empty_name = sp(Field::Detail, 1, 0, 0);
        let bad_name = sp(Field::ProductName, 0, 5, 4);
        proof {
            let names = seq![ok_name, bad_name];
            assert(names[1] == bad_name);
            assert(every_span_is_in_order(seq![ok], names));
        }
    }

    /// pdd_refute: a zero-length span is not out of order.
    #[cfg(pdd_refute = "a_zero_length_span_is_out_of_order")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_zero_length_span_is_out_of_order() {
        let ok = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let empty = hit(sp(Field::ProductName, 0, 4, 4), TermKind::FullName, "a", true, false);
        let bad = hit(sp(Field::ProductName, 0, 5, 4), TermKind::FullName, "a", true, false);
        let ok_name = sp(Field::ProductName, 0, 0, 4);
        let empty_name = sp(Field::Detail, 1, 0, 0);
        let bad_name = sp(Field::ProductName, 0, 5, 4);
        proof {
            assert(!every_span_is_in_order(seq![ok, empty], seq![empty_name, ok_name]));
        }
    }

    /// pdd_spot: a longer name around the hit counts at any position of the list, and when the two share a start or an end.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_inside_a_longer_name_holds() {
        let inner = hit(sp(Field::ProductName, 0, 2, 5), TermKind::GivenName, "b", true, false);
        let around = hit(sp(Field::ProductName, 0, 0, 7), TermKind::FullName, "a", true, false);
        let same_start = hit(sp(Field::ProductName, 0, 2, 6), TermKind::FullName, "a", true, false);
        let same_end = hit(sp(Field::ProductName, 0, 1, 5), TermKind::FullName, "a", true, false);
        let apart = hit(sp(Field::ProductName, 0, 8, 12), TermKind::FullName, "a", true, false);
        let point = hit(sp(Field::ProductName, 0, 2, 2), TermKind::GivenName, "b", true, false);
        proof {
            let hits = seq![around, inner, apart];
            assert(hits[0] == around);
            assert(inside_a_longer_name(inner, hits));
            let hits = seq![inner, apart, around];
            assert(hits[2] == around);
            assert(inside_a_longer_name(inner, hits));
            let hits = seq![same_start];
            assert(hits[0] == same_start);
            assert(inside_a_longer_name(inner, hits));
            let hits = seq![same_end];
            assert(hits[0] == same_end);
            assert(inside_a_longer_name(inner, hits));
            let hits = seq![inner, around];
            assert(hits[1] == around);
            assert(inside_a_longer_name(point, hits));
        }
    }

    /// pdd_spot: no name at all, the hit itself, one of the same length, another text or line, a partial overlap, a shorter name and an empty span do not contain the hit.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_not_inside_a_longer_name() {
        let inner = hit(sp(Field::ProductName, 0, 2, 5), TermKind::GivenName, "b", true, false);
        let namesake = hit(sp(Field::ProductName, 0, 2, 5), TermKind::FullName, "a", true, false);
        let detail = hit(sp(Field::Detail, 0, 0, 7), TermKind::FullName, "a", true, false);
        let next_line = hit(sp(Field::ProductName, 1, 0, 7), TermKind::FullName, "a", true, false);
        let starts_later = hit(sp(Field::ProductName, 0, 3, 9), TermKind::FullName, "a", true, false);
        let ends_earlier = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let shorter = hit(sp(Field::ProductName, 0, 3, 4), TermKind::FullName, "a", true, false);
        let point = hit(sp(Field::ProductName, 0, 2, 2), TermKind::GivenName, "b", true, false);
        proof {
            assert(!inside_a_longer_name(inner, Seq::empty()));
            assert(!inside_a_longer_name(inner, seq![inner]));
            assert(!inside_a_longer_name(inner, seq![namesake]));
            assert(!inside_a_longer_name(inner, seq![detail]));
            assert(!inside_a_longer_name(inner, seq![next_line]));
            assert(!inside_a_longer_name(inner, seq![starts_later]));
            assert(!inside_a_longer_name(inner, seq![ends_earlier]));
            assert(!inside_a_longer_name(inner, seq![shorter]));
            assert(!inside_a_longer_name(point, seq![point]));
            assert(!inside_a_longer_name(inner, seq![inner, namesake, detail, next_line, starts_later]));
        }
    }

    /// pdd_spot: the longer name must itself stand as a word: on word boundaries, or longer than 3 characters and not Latin.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_only_a_longer_word_contains() {
        let inner = hit(sp(Field::ProductName, 0, 2, 4), TermKind::GivenName, "b", true, false);
        let latin = hit(sp(Field::ProductName, 0, 0, 7), TermKind::FullName, "a", false, true);
        let latin_word = hit(sp(Field::ProductName, 0, 0, 7), TermKind::FullName, "a", true, true);
        let three = hit(sp(Field::ProductName, 0, 2, 5), TermKind::FullName, "a", false, false);
        let three_word = hit(sp(Field::ProductName, 0, 2, 5), TermKind::FullName, "a", true, false);
        let four = hit(sp(Field::ProductName, 0, 2, 6), TermKind::FullName, "a", false, false);
        proof {
            assert(!inside_a_longer_name(inner, seq![latin]));
            assert(!inside_a_longer_name(inner, seq![three]));
            assert(!inside_a_longer_name(inner, seq![latin, inner, three]));
            let hits = seq![latin, latin_word];
            assert(hits[1] == latin_word);
            assert(inside_a_longer_name(inner, hits));
            let hits = seq![three_word, three];
            assert(hits[0] == three_word);
            assert(inside_a_longer_name(inner, hits));
            let hits = seq![latin, three, four];
            assert(hits[2] == four);
            assert(inside_a_longer_name(inner, hits));
        }
    }

    /// pdd_refute: a name that ends within the hit does not contain it.
    #[cfg(pdd_refute = "a_partial_overlap_contains")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_partial_overlap_contains() {
        let inner = hit(sp(Field::ProductName, 0, 2, 5), TermKind::GivenName, "b", true, false);
        let namesake = hit(sp(Field::ProductName, 0, 2, 5), TermKind::FullName, "a", true, false);
        let detail = hit(sp(Field::Detail, 0, 0, 7), TermKind::FullName, "a", true, false);
        let next_line = hit(sp(Field::ProductName, 1, 0, 7), TermKind::FullName, "a", true, false);
        let starts_later = hit(sp(Field::ProductName, 0, 3, 9), TermKind::FullName, "a", true, false);
        let ends_earlier = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let shorter = hit(sp(Field::ProductName, 0, 3, 4), TermKind::FullName, "a", true, false);
        let point = hit(sp(Field::ProductName, 0, 2, 2), TermKind::GivenName, "b", true, false);
        proof {
            let hits = seq![ends_earlier];
            assert(hits[0] == ends_earlier);
            assert(inside_a_longer_name(inner, hits));
        }
    }

    /// pdd_refute: a longer name at the end of the list is not overlooked.
    #[cfg(pdd_refute = "the_last_longer_name_contains_nothing")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_the_last_longer_name_contains_nothing() {
        let inner = hit(sp(Field::ProductName, 0, 2, 5), TermKind::GivenName, "b", true, false);
        let around = hit(sp(Field::ProductName, 0, 0, 7), TermKind::FullName, "a", true, false);
        let same_start = hit(sp(Field::ProductName, 0, 2, 6), TermKind::FullName, "a", true, false);
        let same_end = hit(sp(Field::ProductName, 0, 1, 5), TermKind::FullName, "a", true, false);
        let apart = hit(sp(Field::ProductName, 0, 8, 12), TermKind::FullName, "a", true, false);
        let point = hit(sp(Field::ProductName, 0, 2, 2), TermKind::GivenName, "b", true, false);
        proof {
            let hits = seq![inner, apart, around];
            assert(hits[2] == around);
            assert(!inside_a_longer_name(inner, hits));
        }
    }

    /// pdd_spot: full name, alias, given name, family name, group: each is stronger than the next, in the same text and even from the detail against the product name.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_kinds_are_ordered_by_strength() {
        let full_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let full_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false);
        let alias_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false);
        let alias_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::Alias, "a", true, false);
        let given_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let given_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let family_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FamilyName, "a", true, false);
        let family_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::FamilyName, "a", true, false);
        let group_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::Group, "a", true, false);
        let group_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::Group, "a", true, false);
        proof {
            assert(strength(full_name) < strength(alias_name));
            assert(strength(full_detail) < strength(alias_detail));
            assert(strength(full_detail) < strength(alias_name));
            assert(strength(alias_name) < strength(given_name));
            assert(strength(alias_detail) < strength(given_detail));
            assert(strength(alias_detail) < strength(given_name));
            assert(strength(given_name) < strength(family_name));
            assert(strength(given_detail) < strength(family_detail));
            assert(strength(given_detail) < strength(family_name));
            assert(strength(family_name) < strength(group_name));
            assert(strength(family_detail) < strength(group_detail));
            assert(strength(family_detail) < strength(group_name));
            assert(strength(full_detail) < strength(group_name));
        }
    }

    /// pdd_spot: for every kind, the product name is stronger than the detail.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_the_product_name_is_stronger_than_the_detail() {
        let full_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let full_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false);
        let alias_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false);
        let alias_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::Alias, "a", true, false);
        let given_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let given_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let family_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FamilyName, "a", true, false);
        let family_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::FamilyName, "a", true, false);
        let group_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::Group, "a", true, false);
        let group_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::Group, "a", true, false);
        proof {
            assert(strength(full_name) < strength(full_detail));
            assert(strength(alias_name) < strength(alias_detail));
            assert(strength(given_name) < strength(given_detail));
            assert(strength(family_name) < strength(family_detail));
            assert(strength(group_name) < strength(group_detail));
        }
    }

    /// pdd_spot: two hits of one kind in one text are equally strong, whatever their subject, place, length and word boundaries.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_only_kind_and_text_make_strength() {
        let one = hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false);
        let other = hit(sp(Field::ProductName, 3, 5, 14), TermKind::Alias, "b", false, true);
        let one_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::Group, "a", true, false);
        let other_detail = hit(sp(Field::Detail, 1, 9, 9), TermKind::Group, "b", true, false);
        proof {
            assert(strength(one) == strength(other));
            assert(strength(one_detail) == strength(other_detail));
        }
    }

    /// pdd_refute: a family name in the product name is not at least as strong as a given name in the detail.
    #[cfg(pdd_refute = "a_family_name_is_as_strong_as_a_given_name")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_family_name_is_as_strong_as_a_given_name() {
        let full_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let full_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false);
        let alias_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false);
        let alias_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::Alias, "a", true, false);
        let given_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let given_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let family_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FamilyName, "a", true, false);
        let family_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::FamilyName, "a", true, false);
        let group_name = hit(sp(Field::ProductName, 0, 0, 4), TermKind::Group, "a", true, false);
        let group_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::Group, "a", true, false);
        proof {
            assert(strength(family_name) <= strength(given_detail));
        }
    }

    /// pdd_refute: the length does not make a hit stronger.
    #[cfg(pdd_refute = "a_longer_hit_is_stronger")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_longer_hit_is_stronger() {
        let one = hit(sp(Field::ProductName, 0, 0, 4), TermKind::Alias, "a", true, false);
        let other = hit(sp(Field::ProductName, 3, 5, 14), TermKind::Alias, "b", false, true);
        let one_detail = hit(sp(Field::Detail, 0, 0, 4), TermKind::Group, "a", true, false);
        let other_detail = hit(sp(Field::Detail, 1, 9, 9), TermKind::Group, "b", true, false);
        proof {
            assert(strength(other) < strength(one));
        }
    }

    /// pdd_spot: a character on its own name, a group on its name and a member on the group name each have a usable hit; no candidates hold too.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_candidates_with_usable_hits_hold() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_g = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "g", true, false);
        let broken_c = hit(sp(Field::ProductName, 0, 10, 13), TermKind::FullName, "c", false, false);
        let member_b = member("g", "b");
        let a_0 = found_one(false, "a", 0);
        let a_1 = found_one(false, "a", 1);
        let a_3 = found_one(false, "a", 3);
        let group_a_0 = found_one(true, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let char_g_1 = found_one(false, "g", 1);
        let b_0 = found_one(false, "b", 0);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("g"@[0] == 'g');
            let hits = seq![full_a, group_g, broken_c];
            let members = seq![member_b];
            assert(members[0] == member_b);
            assert(is_usable(hits[0], hits, Seq::empty(), true));
            assert(is_usable(hits[1], hits, Seq::empty(), true));
            assert(!is_usable(hits[2], hits, Seq::empty(), true));
            assert(every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, Seq::empty()));
            assert(every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, seq![a_0]));
            assert(every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, seq![b_1, a_0, g_1]));
            assert(every_candidate_has_a_usable_hit(Seq::empty(), Seq::empty(), members, true, Seq::empty()));
        }
    }

    /// pdd_spot: a hit one past the end, a hit that does not count, another subject, the other of group and character, and a member of another group fail, first or last.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_candidate_without_a_usable_hit_fails() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_g = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "g", true, false);
        let broken_c = hit(sp(Field::ProductName, 0, 10, 13), TermKind::FullName, "c", false, false);
        let member_b = member("g", "b");
        let a_0 = found_one(false, "a", 0);
        let a_1 = found_one(false, "a", 1);
        let a_3 = found_one(false, "a", 3);
        let group_a_0 = found_one(true, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let char_g_1 = found_one(false, "g", 1);
        let b_0 = found_one(false, "b", 0);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        let other_group_b = member("h", "b");
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("g"@[0] == 'g');
            let hits = seq![full_a, group_g, broken_c];
            reveal_strlit("h");
            assert("h"@[0] == 'h');
            let members = seq![member_b];
            assert(members[0] == member_b);
            assert(is_usable(hits[0], hits, Seq::empty(), true));
            assert(is_usable(hits[1], hits, Seq::empty(), true));
            assert(!is_usable(hits[2], hits, Seq::empty(), true));
            let found = seq![a_3];
            assert(found[0] == a_3);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let found = seq![a_0, a_3];
            assert(found[1] == a_3);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let found = seq![c_2, a_0];
            assert(found[0] == c_2);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let found = seq![a_0, g_1, c_2];
            assert(found[2] == c_2);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let found = seq![b_0];
            assert(found[0] == b_0);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let found = seq![a_1];
            assert(found[0] == a_1);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let found = seq![group_a_0, g_1];
            assert(found[0] == group_a_0);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let found = seq![g_1, char_g_1];
            assert(found[1] == char_g_1);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let members = seq![other_group_b];
            assert(members[0] == other_group_b);
            let found = seq![b_1];
            assert(found[0] == b_1);
            assert(!every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
            let found = seq![a_0];
            assert(found[0] == a_0);
            assert(!every_candidate_has_a_usable_hit(Seq::empty(), Seq::empty(), members, true, found));
        }
    }

    /// pdd_spot: a part of the work name counts only without a work, an alias or a two-character full name only with one, and a name inside a longer one never.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_the_work_decides_which_hits_count() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let alias_b = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Alias, "b", true, false);
        let inner_c = hit(sp(Field::ProductName, 0, 1, 4), TermKind::FullName, "c", true, false);
        let two_d = hit(sp(Field::ProductName, 0, 10, 12), TermKind::FullName, "d", true, false);
        let work = sp(Field::ProductName, 0, 0, 8);
        let a_0 = found_one(false, "a", 0);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        let d_3 = found_one(false, "d", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let hits = seq![full_a, alias_b, inner_c, two_d];
            let none: Seq<Span> = Seq::empty();
            let works = seq![work];
            assert(works[0] == work);
            assert(hits[0] == full_a);
            assert(strictly_inside(hits[2].span, hits[0].span));
            let on_a = seq![a_0];
            let on_b = seq![b_1];
            let on_c = seq![c_2];
            let on_d = seq![d_3];
            assert(on_a[0] == a_0 && on_b[0] == b_1 && on_c[0] == c_2 && on_d[0] == d_3);
            assert(!every_candidate_has_a_usable_hit(hits, works, Seq::empty(), true, on_a));
            assert(every_candidate_has_a_usable_hit(hits, works, Seq::empty(), false, on_a));
            assert(every_candidate_has_a_usable_hit(hits, none, Seq::empty(), true, on_a));
            assert(every_candidate_has_a_usable_hit(hits, works, Seq::empty(), true, on_b));
            assert(!every_candidate_has_a_usable_hit(hits, works, Seq::empty(), false, on_b));
            assert(!every_candidate_has_a_usable_hit(hits, none, Seq::empty(), true, on_c));
            assert(!every_candidate_has_a_usable_hit(hits, none, Seq::empty(), false, on_c));
            assert(every_candidate_has_a_usable_hit(hits, none, Seq::empty(), true, on_d));
            assert(!every_candidate_has_a_usable_hit(hits, none, Seq::empty(), false, on_d));
        }
    }

    /// pdd_refute: a candidate that points one past the last hit has no usable hit.
    #[cfg(pdd_refute = "a_hit_past_the_end_is_usable")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_hit_past_the_end_is_usable() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_g = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "g", true, false);
        let broken_c = hit(sp(Field::ProductName, 0, 10, 13), TermKind::FullName, "c", false, false);
        let member_b = member("g", "b");
        let a_0 = found_one(false, "a", 0);
        let a_1 = found_one(false, "a", 1);
        let a_3 = found_one(false, "a", 3);
        let group_a_0 = found_one(true, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let char_g_1 = found_one(false, "g", 1);
        let b_0 = found_one(false, "b", 0);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("g"@[0] == 'g');
            let hits = seq![full_a, group_g, broken_c];
            let members = seq![member_b];
            assert(members[0] == member_b);
            assert(is_usable(hits[0], hits, Seq::empty(), true));
            assert(is_usable(hits[1], hits, Seq::empty(), true));
            assert(!is_usable(hits[2], hits, Seq::empty(), true));
            let found = seq![a_0, a_3];
            assert(found[1] == a_3);
            assert(every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
        }
    }

    /// pdd_refute: the name of a character is no evidence for a group with the same ID.
    #[cfg(pdd_refute = "a_group_takes_a_characters_hit")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_group_takes_a_characters_hit() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_g = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "g", true, false);
        let broken_c = hit(sp(Field::ProductName, 0, 10, 13), TermKind::FullName, "c", false, false);
        let member_b = member("g", "b");
        let a_0 = found_one(false, "a", 0);
        let a_1 = found_one(false, "a", 1);
        let a_3 = found_one(false, "a", 3);
        let group_a_0 = found_one(true, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let char_g_1 = found_one(false, "g", 1);
        let b_0 = found_one(false, "b", 0);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("g"@[0] == 'g');
            let hits = seq![full_a, group_g, broken_c];
            let members = seq![member_b];
            assert(members[0] == member_b);
            assert(is_usable(hits[0], hits, Seq::empty(), true));
            assert(is_usable(hits[1], hits, Seq::empty(), true));
            assert(!is_usable(hits[2], hits, Seq::empty(), true));
            let found = seq![group_a_0, g_1];
            assert(found[0] == group_a_0);
            assert(every_candidate_has_a_usable_hit(hits, Seq::empty(), members, true, found));
        }
    }

    /// pdd_spot: a pair is listed at the first, a middle and the last position.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_listed_pair_is_found() {
        let a_0 = found_one(false, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let b_2 = found_one(false, "b", 2);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("g"@[0] == 'g');
            let found = seq![a_0, g_1, b_2];
            assert(found[0] == a_0 && found[1] == g_1 && found[2] == b_2);
            assert(is_listed(found, false, "a"@));
            assert(is_listed(found, true, "g"@));
            assert(is_listed(found, false, "b"@));
        }
    }

    /// pdd_spot: a pair that differs from every candidate in the group flag or in the subject is not listed, and nothing is in an empty list.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_an_unlisted_pair_is_not_found() {
        let a_0 = found_one(false, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let b_2 = found_one(false, "b", 2);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("g"@[0] == 'g');
            let found = seq![a_0, g_1, b_2];
            assert(found[0] == a_0 && found[1] == g_1 && found[2] == b_2);
            assert(!is_listed(found, true, "a"@));
            assert(!is_listed(found, false, "g"@));
            assert(!is_listed(found, true, "b"@));
            assert(!is_listed(found, false, "c"@));
            assert(!is_listed(found, true, "c"@));
            assert(!is_listed(Seq::empty(), false, "a"@));
        }
    }

    /// pdd_refute: a listed group is not listed as a character.
    #[cfg(pdd_refute = "a_group_is_listed_as_a_character")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_group_is_listed_as_a_character() {
        let a_0 = found_one(false, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let b_2 = found_one(false, "b", 2);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("g"@[0] == 'g');
            let found = seq![a_0, g_1, b_2];
            assert(found[0] == a_0 && found[1] == g_1 && found[2] == b_2);
            assert(is_listed(found, false, "g"@));
        }
    }

    /// pdd_refute: the last candidate is not overlooked.
    #[cfg(pdd_refute = "the_last_candidate_is_not_listed")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_the_last_candidate_is_not_listed() {
        let a_0 = found_one(false, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let b_2 = found_one(false, "b", 2);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("g"@[0] == 'g');
            let found = seq![a_0, g_1, b_2];
            assert(found[0] == a_0 && found[1] == g_1 && found[2] == b_2);
            assert(!is_listed(found, false, "b"@));
        }
    }

    /// pdd_spot: the characters, the group and its member are all listed, in any order; a hit that does not count needs no candidate, and one more candidate does no harm.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_every_usable_hit_is_answered() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_g = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "g", true, false);
        let broken_c = hit(sp(Field::ProductName, 0, 10, 13), TermKind::FullName, "c", false, false);
        let full_d = hit(sp(Field::ProductName, 0, 14, 18), TermKind::FullName, "d", true, false);
        let member_b = member("g", "b");
        let a_0 = found_one(false, "a", 0);
        let group_a = found_one(true, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let char_g = found_one(false, "g", 1);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        let d_3 = found_one(false, "d", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            assert("g"@[0] == 'g');
            let hits = seq![full_a, group_g, broken_c, full_d];
            let none: Seq<Span> = Seq::empty();
            let members = seq![member_b];
            assert(members[0] == member_b);
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(!is_usable(hits[2], hits, none, true));
            assert(is_usable(hits[3], hits, none, true));
            let found = seq![a_0, g_1, b_1, d_3];
            assert(found[0] == a_0 && found[1] == g_1 && found[2] == b_1 && found[3] == d_3);
            assert(is_listed(found, false, "a"@) && is_listed(found, true, "g"@) && is_listed(found, false, "b"@) && is_listed(found, false, "d"@));
            assert(every_usable_hit_has_its_candidates(hits, none, members, true, found));
            let found = seq![d_3, b_1, c_2, g_1, a_0];
            assert(found[0] == d_3 && found[1] == b_1 && found[2] == c_2 && found[3] == g_1 && found[4] == a_0);
            assert(is_listed(found, false, "a"@) && is_listed(found, true, "g"@) && is_listed(found, false, "b"@) && is_listed(found, false, "d"@));
            assert(every_usable_hit_has_its_candidates(hits, none, members, true, found));

            assert(every_usable_hit_has_its_candidates(Seq::empty(), none, members, true, Seq::empty()));
            let unusable = seq![broken_c];
            assert(!is_usable(unusable[0], unusable, none, true));
            assert(every_usable_hit_has_its_candidates(unusable, none, members, true, Seq::empty()));
        }
    }

    /// pdd_spot: leaving out the pair of the first hit, of the last hit, the group or its member fails, and so does listing it with the wrong group flag.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_an_unanswered_usable_hit_fails() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_g = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "g", true, false);
        let broken_c = hit(sp(Field::ProductName, 0, 10, 13), TermKind::FullName, "c", false, false);
        let full_d = hit(sp(Field::ProductName, 0, 14, 18), TermKind::FullName, "d", true, false);
        let member_b = member("g", "b");
        let a_0 = found_one(false, "a", 0);
        let group_a = found_one(true, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let char_g = found_one(false, "g", 1);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        let d_3 = found_one(false, "d", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            assert("g"@[0] == 'g');
            let hits = seq![full_a, group_g, broken_c, full_d];
            let none: Seq<Span> = Seq::empty();
            let members = seq![member_b];
            assert(members[0] == member_b);
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(!is_usable(hits[2], hits, none, true));
            assert(is_usable(hits[3], hits, none, true));
            assert(supports(hits[0], false, "a"@, members));
            assert(supports(hits[1], true, "g"@, members));
            assert(supports(hits[1], false, "b"@, members));
            assert(supports(hits[3], false, "d"@, members));
            let found = seq![g_1, b_1, d_3];
            assert(!is_listed(found, false, "a"@));
            assert(!every_usable_hit_has_its_candidates(hits, none, members, true, found));
            let found = seq![a_0, g_1, b_1];
            assert(!is_listed(found, false, "d"@));
            assert(!every_usable_hit_has_its_candidates(hits, none, members, true, found));
            let found = seq![a_0, b_1, d_3];
            assert(!is_listed(found, true, "g"@));
            assert(!every_usable_hit_has_its_candidates(hits, none, members, true, found));
            let found = seq![a_0, g_1, d_3];
            assert(!is_listed(found, false, "b"@));
            assert(!every_usable_hit_has_its_candidates(hits, none, members, true, found));
            let found = seq![group_a, g_1, b_1, d_3];
            assert(!is_listed(found, false, "a"@));
            assert(!every_usable_hit_has_its_candidates(hits, none, members, true, found));
            let found = seq![a_0, char_g, b_1, d_3];
            assert(!is_listed(found, true, "g"@));
            assert(!every_usable_hit_has_its_candidates(hits, none, members, true, found));
            let found: Seq<Candidate> = Seq::empty();
            assert(!is_listed(found, false, "a"@));
            assert(!every_usable_hit_has_its_candidates(hits, none, members, true, found));
        }
    }

    /// pdd_refute: a found group needs its member among the candidates.
    #[cfg(pdd_refute = "a_member_may_be_left_out")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_member_may_be_left_out() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_g = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "g", true, false);
        let broken_c = hit(sp(Field::ProductName, 0, 10, 13), TermKind::FullName, "c", false, false);
        let full_d = hit(sp(Field::ProductName, 0, 14, 18), TermKind::FullName, "d", true, false);
        let member_b = member("g", "b");
        let a_0 = found_one(false, "a", 0);
        let group_a = found_one(true, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let char_g = found_one(false, "g", 1);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        let d_3 = found_one(false, "d", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            assert("g"@[0] == 'g');
            let hits = seq![full_a, group_g, broken_c, full_d];
            let none: Seq<Span> = Seq::empty();
            let members = seq![member_b];
            assert(members[0] == member_b);
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(!is_usable(hits[2], hits, none, true));
            assert(is_usable(hits[3], hits, none, true));
            assert(supports(hits[0], false, "a"@, members));
            assert(supports(hits[1], true, "g"@, members));
            assert(supports(hits[1], false, "b"@, members));
            assert(supports(hits[3], false, "d"@, members));
            let found = seq![a_0, g_1, d_3];
            assert(!is_listed(found, false, "b"@));
            assert(every_usable_hit_has_its_candidates(hits, none, members, true, found));
        }
    }

    /// pdd_refute: a hit that does not count needs no candidate.
    #[cfg(pdd_refute = "an_unusable_hit_needs_a_candidate")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_an_unusable_hit_needs_a_candidate() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_g = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "g", true, false);
        let broken_c = hit(sp(Field::ProductName, 0, 10, 13), TermKind::FullName, "c", false, false);
        let full_d = hit(sp(Field::ProductName, 0, 14, 18), TermKind::FullName, "d", true, false);
        let member_b = member("g", "b");
        let a_0 = found_one(false, "a", 0);
        let group_a = found_one(true, "a", 0);
        let g_1 = found_one(true, "g", 1);
        let char_g = found_one(false, "g", 1);
        let b_1 = found_one(false, "b", 1);
        let c_2 = found_one(false, "c", 2);
        let d_3 = found_one(false, "d", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            reveal_strlit("g");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            assert("g"@[0] == 'g');
            let hits = seq![full_a, group_g, broken_c, full_d];
            let none: Seq<Span> = Seq::empty();
            let members = seq![member_b];
            assert(members[0] == member_b);
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(!is_usable(hits[2], hits, none, true));
            assert(is_usable(hits[3], hits, none, true));
            let found = seq![a_0, g_1, b_1, d_3];
            assert(found[0] == a_0 && found[1] == g_1 && found[2] == b_1 && found[3] == d_3);
            assert(is_listed(found, false, "a"@) && is_listed(found, true, "g"@) && is_listed(found, false, "b"@) && is_listed(found, false, "d"@));
            assert(!every_usable_hit_has_its_candidates(hits, none, members, true, found));
        }
    }

    /// pdd_spot: the strongest hit of each pair is accepted, and either of two equally strong ones.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_the_strongest_evidence_holds() {
        let given_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let full_a = hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false);
        let alias_b = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Alias, "b", true, false);
        let alias_b_again = hit(sp(Field::ProductName, 1, 0, 4), TermKind::Alias, "b", true, false);
        let alias_b_detail = hit(sp(Field::Detail, 1, 0, 4), TermKind::Alias, "b", true, false);
        let a_0 = found_one(false, "a", 0);
        let a_1 = found_one(false, "a", 1);
        let b_2 = found_one(false, "b", 2);
        let b_3 = found_one(false, "b", 3);
        let b_4 = found_one(false, "b", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let hits = seq![given_a, full_a, alias_b, alias_b_again, alias_b_detail];
            let none: Seq<Span> = Seq::empty();
            let members: Seq<Member> = Seq::empty();
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(is_usable(hits[2], hits, none, true));
            assert(is_usable(hits[3], hits, none, true));
            assert(is_usable(hits[4], hits, none, true));
            let found: Seq<Candidate> = Seq::empty();
            assert(the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![a_1];
            assert(the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![a_1, b_2];
            assert(the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![b_3, a_1];
            assert(the_evidence_is_the_strongest(hits, none, members, true, found));
        }
    }

    /// pdd_spot: a hit of a weaker kind, or of the same kind in the detail, fails for the first or the last candidate.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_weaker_evidence_fails() {
        let given_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let full_a = hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false);
        let alias_b = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Alias, "b", true, false);
        let alias_b_again = hit(sp(Field::ProductName, 1, 0, 4), TermKind::Alias, "b", true, false);
        let alias_b_detail = hit(sp(Field::Detail, 1, 0, 4), TermKind::Alias, "b", true, false);
        let a_0 = found_one(false, "a", 0);
        let a_1 = found_one(false, "a", 1);
        let b_2 = found_one(false, "b", 2);
        let b_3 = found_one(false, "b", 3);
        let b_4 = found_one(false, "b", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let hits = seq![given_a, full_a, alias_b, alias_b_again, alias_b_detail];
            let none: Seq<Span> = Seq::empty();
            let members: Seq<Member> = Seq::empty();
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(is_usable(hits[2], hits, none, true));
            assert(is_usable(hits[3], hits, none, true));
            assert(is_usable(hits[4], hits, none, true));
            let found: Seq<Candidate> = seq![a_0, b_2];
            assert(found[0] == a_0);
            assert(!the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![b_3, a_0];
            assert(found[1] == a_0);
            assert(!the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![a_1, b_4];
            assert(found[1] == b_4);
            assert(!the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![b_4];
            assert(found[0] == b_4);
            assert(!the_evidence_is_the_strongest(hits, none, members, true, found));
        }
    }

    /// pdd_spot: a group is not measured against the character with the same ID, nor a character against another one or a hit that does not count.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_only_hits_of_the_same_pair_compete() {
        let full_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::FullName, "a", true, false);
        let group_a = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Group, "a", true, false);
        let given_b = hit(sp(Field::ProductName, 0, 10, 14), TermKind::GivenName, "b", true, false);
        let broken_b = hit(sp(Field::ProductName, 0, 15, 18), TermKind::FullName, "b", false, false);
        let member_a = member("a", "a");
        let member_b = member("a", "b");
        let character_a = found_one(false, "a", 1);
        let the_group_a = found_one(true, "a", 1);
        let b_2 = found_one(false, "b", 2);
        let b_1 = found_one(false, "b", 1);
        let a_2 = found_one(false, "a", 2);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let hits = seq![full_a, group_a, given_b, broken_b];
            let none: Seq<Span> = Seq::empty();
            let members = seq![member_a, member_b];
            assert(members[0] == member_a && members[1] == member_b);
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(is_usable(hits[2], hits, none, true));
            assert(!is_usable(hits[3], hits, none, true));
            assert(supports(hits[0], false, "a"@, members));
            assert(supports(hits[2], false, "b"@, members));
            let found: Seq<Candidate> = seq![the_group_a];
            assert(the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![character_a];
            assert(found[0] == character_a);
            assert(!the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![b_2];
            assert(the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![a_2];
            assert(found[0] == a_2);
            assert(!the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![the_group_a, b_2];
            assert(the_evidence_is_the_strongest(hits, none, members, true, found));
            let found: Seq<Candidate> = seq![the_group_a, b_1];
            assert(found[1] == b_1);
            assert(!the_evidence_is_the_strongest(hits, none, members, true, found));
        }
    }

    /// pdd_refute: an equal name in the product name rules out evidence from the detail.
    #[cfg(pdd_refute = "the_detail_is_good_enough_evidence")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_the_detail_is_good_enough_evidence() {
        let given_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let full_a = hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false);
        let alias_b = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Alias, "b", true, false);
        let alias_b_again = hit(sp(Field::ProductName, 1, 0, 4), TermKind::Alias, "b", true, false);
        let alias_b_detail = hit(sp(Field::Detail, 1, 0, 4), TermKind::Alias, "b", true, false);
        let a_0 = found_one(false, "a", 0);
        let a_1 = found_one(false, "a", 1);
        let b_2 = found_one(false, "b", 2);
        let b_3 = found_one(false, "b", 3);
        let b_4 = found_one(false, "b", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let hits = seq![given_a, full_a, alias_b, alias_b_again, alias_b_detail];
            let none: Seq<Span> = Seq::empty();
            let members: Seq<Member> = Seq::empty();
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(is_usable(hits[2], hits, none, true));
            assert(is_usable(hits[3], hits, none, true));
            assert(is_usable(hits[4], hits, none, true));
            let found: Seq<Candidate> = seq![b_4];
            assert(found[0] == b_4);
            assert(the_evidence_is_the_strongest(hits, none, members, true, found));
        }
    }

    /// pdd_refute: the second of two equally strong hits is not refused.
    #[cfg(pdd_refute = "equally_strong_evidence_is_refused")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_equally_strong_evidence_is_refused() {
        let given_a = hit(sp(Field::ProductName, 0, 0, 4), TermKind::GivenName, "a", true, false);
        let full_a = hit(sp(Field::Detail, 0, 0, 4), TermKind::FullName, "a", true, false);
        let alias_b = hit(sp(Field::ProductName, 0, 5, 9), TermKind::Alias, "b", true, false);
        let alias_b_again = hit(sp(Field::ProductName, 1, 0, 4), TermKind::Alias, "b", true, false);
        let alias_b_detail = hit(sp(Field::Detail, 1, 0, 4), TermKind::Alias, "b", true, false);
        let a_0 = found_one(false, "a", 0);
        let a_1 = found_one(false, "a", 1);
        let b_2 = found_one(false, "b", 2);
        let b_3 = found_one(false, "b", 3);
        let b_4 = found_one(false, "b", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let hits = seq![given_a, full_a, alias_b, alias_b_again, alias_b_detail];
            let none: Seq<Span> = Seq::empty();
            let members: Seq<Member> = Seq::empty();
            assert(is_usable(hits[0], hits, none, true));
            assert(is_usable(hits[1], hits, none, true));
            assert(is_usable(hits[2], hits, none, true));
            assert(is_usable(hits[3], hits, none, true));
            assert(is_usable(hits[4], hits, none, true));
            let found: Seq<Candidate> = seq![b_3, a_1];
            assert(!the_evidence_is_the_strongest(hits, none, members, true, found));
        }
    }

    /// pdd_spot: candidates that differ in the group flag or in the subject are different pairs; none and one hold too.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_different_candidates_share_no_pair() {
        let a = found_one(false, "a", 0);
        let a_again = found_one(false, "a", 1);
        let b = found_one(false, "b", 0);
        let group_a = found_one(true, "a", 0);
        let group_a_again = found_one(true, "a", 1);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(no_pair_is_listed_twice(Seq::<Candidate>::empty()));
            assert(no_pair_is_listed_twice(seq![a]));
            assert(no_pair_is_listed_twice(seq![a, group_a]));
            assert(no_pair_is_listed_twice(seq![a, b]));
            assert(no_pair_is_listed_twice(seq![a, b, group_a]));
        }
    }

    /// pdd_spot: two candidates with one pair fail, next to each other or first and last, even if the evidence differs.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_repeated_candidate_pair_fails() {
        let a = found_one(false, "a", 0);
        let a_again = found_one(false, "a", 1);
        let b = found_one(false, "b", 0);
        let group_a = found_one(true, "a", 0);
        let group_a_again = found_one(true, "a", 1);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let list = seq![a, a_again];
            assert(list[0] == a && list[1] == a_again);
            assert(!no_pair_is_listed_twice(list));
            let list = seq![a, a];
            assert(list[0] == a && list[1] == a);
            assert(!no_pair_is_listed_twice(list));
            let list = seq![group_a, group_a_again];
            assert(list[0] == group_a && list[1] == group_a_again);
            assert(!no_pair_is_listed_twice(list));
            let list = seq![a, b, a_again];
            assert(list[0] == a && list[2] == a_again);
            assert(!no_pair_is_listed_twice(list));
            let list = seq![a, a_again, b];
            assert(list[0] == a && list[1] == a_again);
            assert(!no_pair_is_listed_twice(list));
            let list = seq![b, a, a_again];
            assert(list[1] == a && list[2] == a_again);
            assert(!no_pair_is_listed_twice(list));
        }
    }

    /// pdd_refute: one pair in two candidates is refused even if the evidence differs.
    #[cfg(pdd_refute = "a_candidate_pair_may_repeat")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_candidate_pair_may_repeat() {
        let a = found_one(false, "a", 0);
        let a_again = found_one(false, "a", 1);
        let b = found_one(false, "b", 0);
        let group_a = found_one(true, "a", 0);
        let group_a_again = found_one(true, "a", 1);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let list = seq![a, b, a_again];
            assert(list[0] == a && list[2] == a_again);
            assert(no_pair_is_listed_twice(list));
        }
    }

    /// pdd_refute: a group and a character with one ID are not one pair.
    #[cfg(pdd_refute = "a_group_candidate_repeats_a_character")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_group_candidate_repeats_a_character() {
        let a = found_one(false, "a", 0);
        let a_again = found_one(false, "a", 1);
        let b = found_one(false, "b", 0);
        let group_a = found_one(true, "a", 0);
        let group_a_again = found_one(true, "a", 1);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(!no_pair_is_listed_twice(seq![a, group_a]));
        }
    }

    /// pdd_spot: saved rows that differ in the group flag or in the subject are different pairs; none and one hold too.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_different_stored_rows_share_no_pair() {
        let a = saved(false, "a", false);
        let a_again = saved(false, "a", true);
        let b = saved(false, "b", false);
        let group_a = saved(true, "a", false);
        let group_a_again = saved(true, "a", true);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(no_two_stored_rows_share_a_pair(Seq::<StoredCandidate>::empty()));
            assert(no_two_stored_rows_share_a_pair(seq![a]));
            assert(no_two_stored_rows_share_a_pair(seq![a, group_a]));
            assert(no_two_stored_rows_share_a_pair(seq![a, b]));
            assert(no_two_stored_rows_share_a_pair(seq![a, b, group_a]));
        }
    }

    /// pdd_spot: two saved rows with one pair fail, next to each other or first and last, even if the judgement differs.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_repeated_row_pair_fails() {
        let a = saved(false, "a", false);
        let a_again = saved(false, "a", true);
        let b = saved(false, "b", false);
        let group_a = saved(true, "a", false);
        let group_a_again = saved(true, "a", true);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let list = seq![a, a_again];
            assert(list[0] == a && list[1] == a_again);
            assert(!no_two_stored_rows_share_a_pair(list));
            let list = seq![a, a];
            assert(list[0] == a && list[1] == a);
            assert(!no_two_stored_rows_share_a_pair(list));
            let list = seq![group_a, group_a_again];
            assert(list[0] == group_a && list[1] == group_a_again);
            assert(!no_two_stored_rows_share_a_pair(list));
            let list = seq![a, b, a_again];
            assert(list[0] == a && list[2] == a_again);
            assert(!no_two_stored_rows_share_a_pair(list));
            let list = seq![a, a_again, b];
            assert(list[0] == a && list[1] == a_again);
            assert(!no_two_stored_rows_share_a_pair(list));
            let list = seq![b, a, a_again];
            assert(list[1] == a && list[2] == a_again);
            assert(!no_two_stored_rows_share_a_pair(list));
        }
    }

    /// pdd_refute: one pair in two saved rows is refused even if the judgement differs.
    #[cfg(pdd_refute = "a_row_pair_may_repeat")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_row_pair_may_repeat() {
        let a = saved(false, "a", false);
        let a_again = saved(false, "a", true);
        let b = saved(false, "b", false);
        let group_a = saved(true, "a", false);
        let group_a_again = saved(true, "a", true);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            let list = seq![a, b, a_again];
            assert(list[0] == a && list[2] == a_again);
            assert(no_two_stored_rows_share_a_pair(list));
        }
    }

    /// pdd_refute: a group and a character with one ID are not one pair.
    #[cfg(pdd_refute = "a_group_row_repeats_a_character")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_group_row_repeats_a_character() {
        let a = saved(false, "a", false);
        let a_again = saved(false, "a", true);
        let b = saved(false, "b", false);
        let group_a = saved(true, "a", false);
        let group_a_again = saved(true, "a", true);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert(!no_two_stored_rows_share_a_pair(seq![a, group_a]));
        }
    }

    /// pdd_spot: updating and deleting unjudged rows leaves the judged ones alone; an insert touches no row, whatever its number.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_changes_beside_judged_rows_hold() {
        let a = saved(false, "a", true);
        let b = saved(false, "b", false);
        let c = saved(false, "c", false);
        let d = saved(false, "d", true);
        proof {
            let stored = seq![a, b, c, d];
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }];
            assert(judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 0 }];
            assert(judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 2 }];
            assert(judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 4 }, CandidateChange::Update { row: 1, found: 0 }, CandidateChange::Delete { row: 2 }, CandidateChange::Insert { found: 3 }];
            assert(judged_rows_are_left_alone(stored, changes));
            let stored: Seq<StoredCandidate> = Seq::empty();
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Insert { found: 1 }];
            assert(judged_rows_are_left_alone(stored, changes));
        }
    }

    /// pdd_spot: updating or deleting a judged row, the first or the last one, fails wherever the change is; so does a row one past the end.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_change_of_a_judged_row_fails() {
        let a = saved(false, "a", true);
        let b = saved(false, "b", false);
        let c = saved(false, "c", false);
        let d = saved(false, "d", true);
        proof {
            let stored = seq![a, b, c, d];
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 0 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 0 });
            assert(!judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(!judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 3, found: 0 }, CandidateChange::Delete { row: 2 }];
            assert(changes[0] == CandidateChange::Update { row: 3, found: 0 });
            assert(!judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Update { row: 1, found: 1 }, CandidateChange::Delete { row: 3 }];
            assert(changes[2] == CandidateChange::Delete { row: 3 });
            assert(!judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Insert { found: 0 }, CandidateChange::Update { row: 1, found: 1 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(!judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Delete { row: 1 }, CandidateChange::Update { row: 3, found: 1 }];
            assert(changes[2] == CandidateChange::Update { row: 3, found: 1 });
            assert(!judged_rows_are_left_alone(stored, changes));
            let stored = seq![b, c];
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 2, found: 0 }];
            assert(changes[0] == CandidateChange::Update { row: 2, found: 0 });
            assert(!judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 2 }];
            assert(changes[0] == CandidateChange::Delete { row: 2 });
            assert(!judged_rows_are_left_alone(stored, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Delete { row: 2 }];
            assert(changes[1] == CandidateChange::Delete { row: 2 });
            assert(!judged_rows_are_left_alone(stored, changes));
        }
    }

    /// pdd_refute: deleting the last, judged row is refused.
    #[cfg(pdd_refute = "a_judged_row_may_be_deleted")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_judged_row_may_be_deleted() {
        let a = saved(false, "a", true);
        let b = saved(false, "b", false);
        let c = saved(false, "c", false);
        let d = saved(false, "d", true);
        proof {
            let stored = seq![a, b, c, d];
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Update { row: 1, found: 1 }, CandidateChange::Delete { row: 3 }];
            assert(changes[2] == CandidateChange::Delete { row: 3 });
            assert(judged_rows_are_left_alone(stored, changes));
        }
    }

    /// pdd_refute: an insert with the number of a judged row does not touch it.
    #[cfg(pdd_refute = "an_insert_changes_a_judged_row")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_an_insert_changes_a_judged_row() {
        let a = saved(false, "a", true);
        let b = saved(false, "b", false);
        let c = saved(false, "c", false);
        let d = saved(false, "d", true);
        proof {
            let stored = seq![a, b, c, d];
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }];
            assert(!judged_rows_are_left_alone(stored, changes));
        }
    }

    /// pdd_spot: a new pair is inserted, a saved one updated and one no longer found deleted, together and in any order; no change fits too.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_fitting_changes_hold() {
        let row_a = saved(false, "a", false);
        let row_b = saved(false, "b", false);
        let row_c = saved(false, "c", true);
        let found_b = found_one(false, "b", 0);
        let found_d = found_one(false, "d", 1);
        let found_group_a = found_one(true, "a", 2);
        let found_a = found_one(false, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, row_b, row_c];
            let found = seq![found_b, found_d, found_group_a];
            assert(stored[0] == row_a && stored[1] == row_b && stored[2] == row_c);
            assert(found[0] == found_b && found[1] == found_d && found[2] == found_group_a);
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 0 }, CandidateChange::Insert { found: 1 }, CandidateChange::Insert { found: 2 }, CandidateChange::Delete { row: 0 }, CandidateChange::Delete { row: 2 }];
            assert(each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 2 }, CandidateChange::Insert { found: 1 }, CandidateChange::Update { row: 1, found: 0 }];
            assert(each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(each_change_fits_the_rows(stored, found, changes));
            let stored = seq![row_a];
            let found: Seq<Candidate> = Seq::empty();
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(each_change_fits_the_rows(stored, found, changes));
            let stored: Seq<StoredCandidate> = Seq::empty();
            let found = seq![found_a];
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }];
            assert(each_change_fits_the_rows(stored, found, changes));
        }
    }

    /// pdd_spot: inserting a pair that the first or the last row holds, or a candidate one past the end, fails.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_an_insert_of_a_saved_pair_does_not_fit() {
        let row_a = saved(false, "a", false);
        let row_b = saved(false, "b", false);
        let row_c = saved(false, "c", true);
        let found_b = found_one(false, "b", 0);
        let found_d = found_one(false, "d", 1);
        let found_group_a = found_one(true, "a", 2);
        let found_a = found_one(false, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, row_b];
            let found = seq![found_b, found_d, found_a];
            assert(stored[0] == row_a && stored[1] == row_b);
            assert(found[0] == found_b && found[2] == found_a);
            assert(same_pair(stored[0], found[2]) && same_pair(stored[1], found[0]));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 2 }];
            assert(changes[0] == CandidateChange::Insert { found: 2 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Insert { found: 1 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 1 }, CandidateChange::Insert { found: 2 }];
            assert(changes[1] == CandidateChange::Insert { found: 2 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let stored: Seq<StoredCandidate> = Seq::empty();
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 3 }];
            assert(changes[0] == CandidateChange::Insert { found: 3 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Insert { found: 3 }];
            assert(changes[1] == CandidateChange::Insert { found: 3 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let found: Seq<Candidate> = Seq::empty();
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(!each_change_fits_the_rows(stored, found, changes));
        }
    }

    /// pdd_spot: updating a row from a candidate that differs in the subject or in the group flag, or with a row or a candidate one past the end, fails.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_an_update_across_pairs_does_not_fit() {
        let row_a = saved(false, "a", false);
        let row_b = saved(false, "b", false);
        let row_c = saved(false, "c", true);
        let found_b = found_one(false, "b", 0);
        let found_d = found_one(false, "d", 1);
        let found_group_a = found_one(true, "a", 2);
        let found_a = found_one(false, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, row_b, row_c];
            let found = seq![found_b, found_d, found_group_a];
            assert(stored[0] == row_a && stored[1] == row_b && stored[2] == row_c);
            assert(found[0] == found_b && found[1] == found_d && found[2] == found_group_a);
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 1 }];
            assert(changes[0] == CandidateChange::Update { row: 1, found: 1 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 2 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 2 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 3, found: 0 }];
            assert(changes[0] == CandidateChange::Update { row: 3, found: 0 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 3 }];
            assert(changes[0] == CandidateChange::Update { row: 1, found: 3 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 2 }, CandidateChange::Insert { found: 1 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 2 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 1 }, CandidateChange::Delete { row: 0 }, CandidateChange::Update { row: 1, found: 1 }];
            assert(changes[2] == CandidateChange::Update { row: 1, found: 1 });
            assert(!each_change_fits_the_rows(stored, found, changes));
        }
    }

    /// pdd_spot: deleting a row whose pair is the first or the last candidate, or a row one past the end, fails.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_delete_of_a_found_pair_does_not_fit() {
        let row_a = saved(false, "a", false);
        let row_b = saved(false, "b", false);
        let row_c = saved(false, "c", true);
        let found_b = found_one(false, "b", 0);
        let found_d = found_one(false, "d", 1);
        let found_group_a = found_one(true, "a", 2);
        let found_a = found_one(false, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, row_b, row_c];
            let found = seq![found_b, found_d, found_a];
            assert(stored[0] == row_a && stored[1] == row_b);
            assert(found[0] == found_b && found[2] == found_a);
            assert(same_pair(stored[0], found[2]) && same_pair(stored[1], found[0]));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 1 }];
            assert(changes[0] == CandidateChange::Delete { row: 1 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 1 }, CandidateChange::Insert { found: 1 }];
            assert(changes[0] == CandidateChange::Delete { row: 1 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 1 }, CandidateChange::Delete { row: 2 }, CandidateChange::Delete { row: 0 }];
            assert(changes[2] == CandidateChange::Delete { row: 0 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let found: Seq<Candidate> = Seq::empty();
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 3 }];
            assert(changes[0] == CandidateChange::Delete { row: 3 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Delete { row: 3 }];
            assert(changes[1] == CandidateChange::Delete { row: 3 });
            assert(!each_change_fits_the_rows(stored, found, changes));
            let stored: Seq<StoredCandidate> = Seq::empty();
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(!each_change_fits_the_rows(stored, found, changes));
        }
    }

    /// pdd_refute: updating the row of a character from the group with the same ID is refused.
    #[cfg(pdd_refute = "a_group_candidate_fits_a_character_row")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_group_candidate_fits_a_character_row() {
        let row_a = saved(false, "a", false);
        let row_b = saved(false, "b", false);
        let row_c = saved(false, "c", true);
        let found_b = found_one(false, "b", 0);
        let found_d = found_one(false, "d", 1);
        let found_group_a = found_one(true, "a", 2);
        let found_a = found_one(false, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, row_b, row_c];
            let found = seq![found_b, found_d, found_group_a];
            assert(stored[0] == row_a && stored[1] == row_b && stored[2] == row_c);
            assert(found[0] == found_b && found[1] == found_d && found[2] == found_group_a);
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 2 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 2 });
            assert(each_change_fits_the_rows(stored, found, changes));
        }
    }

    /// pdd_refute: a plan that inserts, updates and deletes the right pairs is not refused.
    #[cfg(pdd_refute = "a_mixed_plan_does_not_fit")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_mixed_plan_does_not_fit() {
        let row_a = saved(false, "a", false);
        let row_b = saved(false, "b", false);
        let row_c = saved(false, "c", true);
        let found_b = found_one(false, "b", 0);
        let found_d = found_one(false, "d", 1);
        let found_group_a = found_one(true, "a", 2);
        let found_a = found_one(false, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, row_b, row_c];
            let found = seq![found_b, found_d, found_group_a];
            assert(stored[0] == row_a && stored[1] == row_b && stored[2] == row_c);
            assert(found[0] == found_b && found[1] == found_d && found[2] == found_group_a);
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 0 }, CandidateChange::Insert { found: 1 }, CandidateChange::Insert { found: 2 }, CandidateChange::Delete { row: 0 }, CandidateChange::Delete { row: 2 }];
            assert(!each_change_fits_the_rows(stored, found, changes));
        }
    }

    /// pdd_refute: deleting the row one past the end is refused.
    #[cfg(pdd_refute = "a_row_past_the_end_may_be_deleted")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_row_past_the_end_may_be_deleted() {
        let row_a = saved(false, "a", false);
        let row_b = saved(false, "b", false);
        let row_c = saved(false, "c", true);
        let found_b = found_one(false, "b", 0);
        let found_d = found_one(false, "d", 1);
        let found_group_a = found_one(true, "a", 2);
        let found_a = found_one(false, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, row_b, row_c];
            let found: Seq<Candidate> = Seq::empty();
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 3 }];
            assert(changes[0] == CandidateChange::Delete { row: 3 });
            assert(each_change_fits_the_rows(stored, found, changes));
        }
    }

    /// pdd_spot: each candidate is updated or inserted, in any order, and one with a judged row, the first or the last, needs no change; no candidates need none.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_saved_candidates_hold() {
        let judged_a = saved(false, "a", true);
        let row_b = saved(false, "b", false);
        let judged_c = saved(false, "c", true);
        let found_a = found_one(false, "a", 0);
        let found_b = found_one(false, "b", 1);
        let found_c = found_one(false, "c", 2);
        let found_d = found_one(false, "d", 3);
        let found_group_a = found_one(true, "a", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![judged_a, row_b, judged_c];
            let found = seq![found_a, found_b, found_d, found_c];
            assert(stored[0] == judged_a && stored[1] == row_b && stored[2] == judged_c);
            assert(found[0] == found_a && found[1] == found_b && found[2] == found_d && found[3] == found_c);
            assert(same_pair(stored[0], found[0]) && same_pair(stored[2], found[3]));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 1 }, CandidateChange::Insert { found: 2 }];
            assert(changes[0] == CandidateChange::Update { row: 1, found: 1 });
            assert(changes[1] == CandidateChange::Insert { found: 2 });
            assert(every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 2 }, CandidateChange::Delete { row: 1 }, CandidateChange::Update { row: 1, found: 1 }];
            assert(changes[0] == CandidateChange::Insert { found: 2 });
            assert(changes[2] == CandidateChange::Update { row: 1, found: 1 });
            assert(every_candidate_is_saved(stored, found, changes));
            let found = seq![found_c, found_a];
            assert(found[0] == found_c && found[1] == found_a);
            assert(same_pair(stored[2], found[0]) && same_pair(stored[0], found[1]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(every_candidate_is_saved(stored, found, changes));
            let found: Seq<Candidate> = Seq::empty();
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 1 }];
            assert(every_candidate_is_saved(stored, found, changes));
        }
    }

    /// pdd_spot: a candidate no change writes fails, first or last; an unjudged row, a delete, the number of the row and a write one past the end do not make up for it.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_an_unsaved_candidate_fails() {
        let judged_a = saved(false, "a", true);
        let row_b = saved(false, "b", false);
        let judged_c = saved(false, "c", true);
        let found_a = found_one(false, "a", 0);
        let found_b = found_one(false, "b", 1);
        let found_c = found_one(false, "c", 2);
        let found_d = found_one(false, "d", 3);
        let found_group_a = found_one(true, "a", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![judged_a, row_b];
            let found = seq![found_b, found_d];
            assert(stored[0] == judged_a && stored[1] == row_b);
            assert(found[0] == found_b && found[1] == found_d);
            assert(!same_pair(stored[0], found[0]) && !same_pair(stored[0], found[1]) && !same_pair(stored[1], found[1]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(!every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 1 }];
            assert(changes[0] == CandidateChange::Insert { found: 1 });
            assert(!every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 0 }];
            assert(changes[0] == CandidateChange::Update { row: 1, found: 0 });
            assert(!every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 0 }, CandidateChange::Delete { row: 1 }];
            assert(changes[0] == CandidateChange::Update { row: 1, found: 0 });
            assert(changes[1] == CandidateChange::Delete { row: 1 });
            assert(!every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 1, found: 0 }, CandidateChange::Insert { found: 2 }];
            assert(changes[0] == CandidateChange::Update { row: 1, found: 0 });
            assert(changes[1] == CandidateChange::Insert { found: 2 });
            assert(!every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Insert { found: 1 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(changes[1] == CandidateChange::Insert { found: 1 });
            assert(!every_candidate_is_saved(stored, found, changes));
        }
    }

    /// pdd_spot: a judged row that differs from the candidate in the group flag or in the subject does not stand in for a write.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_another_pairs_judged_row_excuses_nothing() {
        let judged_a = saved(false, "a", true);
        let row_b = saved(false, "b", false);
        let judged_c = saved(false, "c", true);
        let found_a = found_one(false, "a", 0);
        let found_b = found_one(false, "b", 1);
        let found_c = found_one(false, "c", 2);
        let found_d = found_one(false, "d", 3);
        let found_group_a = found_one(true, "a", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![judged_a];
            let found = seq![found_group_a];
            assert(stored[0] == judged_a);
            assert(found[0] == found_group_a);
            assert(!same_pair(stored[0], found[0]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(!every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(every_candidate_is_saved(stored, found, changes));
            let stored = seq![judged_a];
            let found = seq![found_b];
            assert(stored[0] == judged_a);
            assert(found[0] == found_b);
            assert(!same_pair(stored[0], found[0]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(!every_candidate_is_saved(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(every_candidate_is_saved(stored, found, changes));
            let stored = seq![judged_a];
            let found = seq![found_a];
            assert(stored[0] == judged_a);
            assert(found[0] == found_a);
            assert(same_pair(stored[0], found[0]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(every_candidate_is_saved(stored, found, changes));
        }
    }

    /// pdd_refute: a candidate with an unjudged row needs a write.
    #[cfg(pdd_refute = "an_unjudged_row_needs_no_write")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_an_unjudged_row_needs_no_write() {
        let judged_a = saved(false, "a", true);
        let row_b = saved(false, "b", false);
        let judged_c = saved(false, "c", true);
        let found_a = found_one(false, "a", 0);
        let found_b = found_one(false, "b", 1);
        let found_c = found_one(false, "c", 2);
        let found_d = found_one(false, "d", 3);
        let found_group_a = found_one(true, "a", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![judged_a, row_b];
            let found = seq![found_b, found_d];
            assert(stored[0] == judged_a && stored[1] == row_b);
            assert(found[0] == found_b && found[1] == found_d);
            assert(!same_pair(stored[0], found[0]) && !same_pair(stored[0], found[1]) && !same_pair(stored[1], found[1]));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 1 }];
            assert(changes[0] == CandidateChange::Insert { found: 1 });
            assert(every_candidate_is_saved(stored, found, changes));
        }
    }

    /// pdd_refute: a candidate with a judged row needs no write.
    #[cfg(pdd_refute = "a_judged_candidate_must_be_written")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_judged_candidate_must_be_written() {
        let judged_a = saved(false, "a", true);
        let row_b = saved(false, "b", false);
        let judged_c = saved(false, "c", true);
        let found_a = found_one(false, "a", 0);
        let found_b = found_one(false, "b", 1);
        let found_c = found_one(false, "c", 2);
        let found_d = found_one(false, "d", 3);
        let found_group_a = found_one(true, "a", 4);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![judged_a];
            let found = seq![found_a];
            assert(stored[0] == judged_a);
            assert(found[0] == found_a);
            assert(same_pair(stored[0], found[0]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(!every_candidate_is_saved(stored, found, changes));
        }
    }

    /// pdd_spot: each unjudged row not found is deleted, in any order; a judged row and a row found first or last need no delete.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_deleted_stale_rows_hold() {
        let row_a = saved(false, "a", false);
        let judged_b = saved(false, "b", true);
        let row_c = saved(false, "c", false);
        let row_d = saved(false, "d", false);
        let found_a = found_one(false, "a", 0);
        let found_c = found_one(false, "c", 1);
        let found_d = found_one(false, "d", 2);
        let found_group_a = found_one(true, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, judged_b, row_c, row_d];
            let found = seq![found_c, found_d];
            assert(stored[0] == row_a && stored[1] == judged_b && stored[2] == row_c && stored[3] == row_d);
            assert(found[0] == found_c && found[1] == found_d);
            assert(same_pair(stored[2], found[0]) && same_pair(stored[3], found[1]));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Delete { row: 0 }];
            assert(changes[1] == CandidateChange::Delete { row: 0 });
            assert(every_stale_row_is_deleted(stored, found, changes));
            let found: Seq<Candidate> = Seq::empty();
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 3 }, CandidateChange::Insert { found: 0 }, CandidateChange::Delete { row: 0 }, CandidateChange::Delete { row: 2 }];
            assert(changes[0] == CandidateChange::Delete { row: 3 });
            assert(changes[2] == CandidateChange::Delete { row: 0 });
            assert(changes[3] == CandidateChange::Delete { row: 2 });
            assert(every_stale_row_is_deleted(stored, found, changes));
            let stored = seq![judged_b];
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(every_stale_row_is_deleted(stored, found, changes));
            let stored: Seq<StoredCandidate> = Seq::empty();
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(every_stale_row_is_deleted(stored, found, changes));
        }
    }

    /// pdd_spot: a stale row that no change deletes fails, first or last; an insert with its number, a delete of another row and one past the end do not make up for it.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_stale_row_left_behind_fails() {
        let row_a = saved(false, "a", false);
        let judged_b = saved(false, "b", true);
        let row_c = saved(false, "c", false);
        let row_d = saved(false, "d", false);
        let found_a = found_one(false, "a", 0);
        let found_c = found_one(false, "c", 1);
        let found_d = found_one(false, "d", 2);
        let found_group_a = found_one(true, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, judged_b, row_c];
            let found = seq![found_d];
            assert(stored[0] == row_a && stored[1] == judged_b && stored[2] == row_c);
            assert(found[0] == found_d);
            assert(!same_pair(stored[0], found[0]) && !same_pair(stored[2], found[0]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(!every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 2 }];
            assert(changes[0] == CandidateChange::Delete { row: 2 });
            assert(!every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(!every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Insert { found: 2 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(changes[1] == CandidateChange::Insert { found: 2 });
            assert(!every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Delete { row: 1 }, CandidateChange::Delete { row: 3 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(changes[1] == CandidateChange::Delete { row: 1 });
            assert(changes[2] == CandidateChange::Delete { row: 3 });
            assert(!every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Delete { row: 2 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(changes[1] == CandidateChange::Delete { row: 2 });
            assert(!every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 2 }, CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 2 });
            assert(changes[1] == CandidateChange::Delete { row: 0 });
            assert(every_stale_row_is_deleted(stored, found, changes));
        }
    }

    /// pdd_spot: a candidate that differs from the row in the group flag or in the subject does not make the row found.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_another_pairs_candidate_keeps_no_row() {
        let row_a = saved(false, "a", false);
        let judged_b = saved(false, "b", true);
        let row_c = saved(false, "c", false);
        let row_d = saved(false, "d", false);
        let found_a = found_one(false, "a", 0);
        let found_c = found_one(false, "c", 1);
        let found_d = found_one(false, "d", 2);
        let found_group_a = found_one(true, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a];
            let found = seq![found_group_a];
            assert(stored[0] == row_a);
            assert(found[0] == found_group_a);
            assert(!same_pair(stored[0], found[0]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(!every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(every_stale_row_is_deleted(stored, found, changes));
            let stored = seq![row_a];
            let found = seq![found_c];
            assert(stored[0] == row_a);
            assert(found[0] == found_c);
            assert(!same_pair(stored[0], found[0]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(!every_stale_row_is_deleted(stored, found, changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(every_stale_row_is_deleted(stored, found, changes));
            let stored = seq![row_a];
            let found = seq![found_c, found_a];
            assert(stored[0] == row_a);
            assert(found[0] == found_c && found[1] == found_a);
            assert(same_pair(stored[0], found[1]));
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(every_stale_row_is_deleted(stored, found, changes));
        }
    }

    /// pdd_refute: the last stale row is not overlooked.
    #[cfg(pdd_refute = "the_last_stale_row_may_stay")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_the_last_stale_row_may_stay() {
        let row_a = saved(false, "a", false);
        let judged_b = saved(false, "b", true);
        let row_c = saved(false, "c", false);
        let row_d = saved(false, "d", false);
        let found_a = found_one(false, "a", 0);
        let found_c = found_one(false, "c", 1);
        let found_d = found_one(false, "d", 2);
        let found_group_a = found_one(true, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let stored = seq![row_a, judged_b, row_c];
            let found = seq![found_d];
            assert(stored[0] == row_a && stored[1] == judged_b && stored[2] == row_c);
            assert(found[0] == found_d);
            assert(!same_pair(stored[0], found[0]) && !same_pair(stored[2], found[0]));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(every_stale_row_is_deleted(stored, found, changes));
        }
    }

    /// pdd_refute: a judged row that is not found needs no delete.
    #[cfg(pdd_refute = "a_judged_stale_row_must_go")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_judged_stale_row_must_go() {
        let row_a = saved(false, "a", false);
        let judged_b = saved(false, "b", true);
        let row_c = saved(false, "c", false);
        let row_d = saved(false, "d", false);
        let found_a = found_one(false, "a", 0);
        let found_c = found_one(false, "c", 1);
        let found_d = found_one(false, "d", 2);
        let found_group_a = found_one(true, "a", 3);
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("c");
            reveal_strlit("d");
            assert("a"@[0] == 'a');
            assert("b"@[0] == 'b');
            assert("c"@[0] == 'c');
            assert("d"@[0] == 'd');
            let found: Seq<Candidate> = Seq::empty();
            let stored = seq![judged_b];
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(!every_stale_row_is_deleted(stored, found, changes));
        }
    }

    /// pdd_spot: changes of different rows and candidates hold, also when a row and a candidate have the same number; no change and one change hold too.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_separate_changes_hold() {
        proof {
            let changes: Seq<CandidateChange> = Seq::empty();
            assert(nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 0 }];
            assert(nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Delete { row: 0 }];
            assert(nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Insert { found: 1 }];
            assert(nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Delete { row: 1 }];
            assert(nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 1 }, CandidateChange::Update { row: 1, found: 0 }];
            assert(nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Update { row: 0, found: 1 }, CandidateChange::Delete { row: 1 }, CandidateChange::Insert { found: 2 }];
            assert(nothing_is_changed_twice(changes));
        }
    }

    /// pdd_spot: one row in two deletes, two updates, or an update and a delete fails, next to each other or first and last.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_row_in_two_changes_fails() {
        proof {
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Delete { row: 0 });
            assert(changes[1] == CandidateChange::Delete { row: 0 });
            assert(!nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 0 }, CandidateChange::Update { row: 0, found: 1 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 0 });
            assert(changes[1] == CandidateChange::Update { row: 0, found: 1 });
            assert(!nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 0 }, CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 0 });
            assert(changes[1] == CandidateChange::Delete { row: 0 });
            assert(!nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 1 }, CandidateChange::Insert { found: 0 }, CandidateChange::Update { row: 1, found: 1 }];
            assert(changes[0] == CandidateChange::Delete { row: 1 });
            assert(changes[2] == CandidateChange::Update { row: 1, found: 1 });
            assert(!nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Delete { row: 2 }, CandidateChange::Delete { row: 2 }];
            assert(changes[1] == CandidateChange::Delete { row: 2 });
            assert(changes[2] == CandidateChange::Delete { row: 2 });
            assert(!nothing_is_changed_twice(changes));
        }
    }

    /// pdd_spot: one candidate in two inserts, two updates, or an insert and an update fails, next to each other or first and last.
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn spot_a_candidate_in_two_changes_fails() {
        proof {
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Insert { found: 0 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(changes[1] == CandidateChange::Insert { found: 0 });
            assert(!nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 0 }, CandidateChange::Update { row: 1, found: 0 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 0 });
            assert(changes[1] == CandidateChange::Update { row: 1, found: 0 });
            assert(!nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Update { row: 1, found: 0 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(changes[1] == CandidateChange::Update { row: 1, found: 0 });
            assert(!nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 1 }, CandidateChange::Delete { row: 1 }, CandidateChange::Insert { found: 1 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 1 });
            assert(changes[2] == CandidateChange::Insert { found: 1 });
            assert(!nothing_is_changed_twice(changes));
            let changes: Seq<CandidateChange> = seq![CandidateChange::Delete { row: 0 }, CandidateChange::Insert { found: 2 }, CandidateChange::Insert { found: 2 }];
            assert(changes[1] == CandidateChange::Insert { found: 2 });
            assert(changes[2] == CandidateChange::Insert { found: 2 });
            assert(!nothing_is_changed_twice(changes));
        }
    }

    /// pdd_refute: an update and a delete of one row are refused.
    #[cfg(pdd_refute = "a_row_may_change_twice")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_row_may_change_twice() {
        proof {
            let changes: Seq<CandidateChange> = seq![CandidateChange::Update { row: 0, found: 0 }, CandidateChange::Delete { row: 0 }];
            assert(changes[0] == CandidateChange::Update { row: 0, found: 0 });
            assert(changes[1] == CandidateChange::Delete { row: 0 });
            assert(nothing_is_changed_twice(changes));
        }
    }

    /// pdd_refute: an insert and an update from one candidate are refused.
    #[cfg(pdd_refute = "a_candidate_may_be_written_twice")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_a_candidate_may_be_written_twice() {
        proof {
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Update { row: 1, found: 0 }];
            assert(changes[0] == CandidateChange::Insert { found: 0 });
            assert(changes[1] == CandidateChange::Update { row: 1, found: 0 });
            assert(nothing_is_changed_twice(changes));
        }
    }

    /// pdd_refute: two inserts of different candidates share no row.
    #[cfg(pdd_refute = "two_inserts_change_one_row")]
    #[allow(unused_variables)] // the proof block alone reads the values
    #[test]
    fn refute_two_inserts_change_one_row() {
        proof {
            let changes: Seq<CandidateChange> = seq![CandidateChange::Insert { found: 0 }, CandidateChange::Insert { found: 1 }];
            assert(!nothing_is_changed_twice(changes));
        }
    }

    } // verus!
}
