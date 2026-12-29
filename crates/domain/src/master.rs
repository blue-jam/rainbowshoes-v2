//! What an import of works, characters and groups writes.

use vstd::prelude::*;

verus! {

/// What makes two records the same one. A work is its Wikidata ID. A character or a group is
/// its work's Wikidata ID and its normalized name.
#[verifier::external_derive]
#[derive(Clone)]
pub struct MasterKey {
    pub scope: String,
    pub name: String,
}

/// One write of an import. There is no way to say "delete".
#[derive(Clone, Copy)]
pub enum Change {
    /// Add the fetched record at `item` as a new row.
    Insert { item: usize },
    /// Refresh the existing row at `row` from the fetched record at `item`.
    Update { row: usize, item: usize },
}

impl Change {
    /// The position of the fetched record this change writes.
    pub open spec fn item_index(self) -> int {
        match self {
            Change::Insert { item } => item as int,
            Change::Update { item, .. } => item as int,
        }
    }
}

/// Two keys name the same record.
pub open spec fn same_key(a: MasterKey, b: MasterKey) -> bool {
    a.scope@ == b.scope@ && a.name@ == b.name@
}

/// データベースの行は、キーが重ならない(一意制約が守る)。
pub open spec fn no_two_rows_share_a_key(rows: Seq<MasterKey>) -> bool {
    forall|i: int, j: int|
        0 <= i < rows.len() && 0 <= j < rows.len() && same_key(rows[i], rows[j]) ==> i == j
}

/// IMPORT-4: 名前は 1 文字以上 200 文字以下。
pub open spec fn has_a_registrable_name(key: MasterKey) -> bool {
    1 <= key.name@.len() <= 200
}

/// IMPORT-4: 書き込むのは、取得した項目のうち、名前が登録できるものだけ。
pub open spec fn only_fetched_items_with_registrable_names_are_written(
    fetched: Seq<MasterKey>,
    changes: Seq<Change>,
) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> {
            &&& 0 <= #[trigger] changes[c].item_index() < fetched.len()
            &&& has_a_registrable_name(fetched[changes[c].item_index()])
        }
}

/// 名前が登録できる取得項目は、すべて書き込まれる。
pub open spec fn every_registrable_item_is_written(
    fetched: Seq<MasterKey>,
    changes: Seq<Change>,
) -> bool {
    forall|i: int|
        0 <= i < fetched.len() && has_a_registrable_name(#[trigger] fetched[i]) ==> exists|c: int|
            0 <= c < changes.len() && same_key(fetched[changes[c].item_index()], fetched[i])
}

/// IMPORT-5: 同じキーへの書き込みは1回だけ。
pub open spec fn each_key_is_written_at_most_once(
    fetched: Seq<MasterKey>,
    changes: Seq<Change>,
) -> bool {
    forall|c: int, d: int|
        0 <= c < changes.len() && 0 <= d < changes.len() && same_key(
            fetched[changes[c].item_index()],
            fetched[changes[d].item_index()],
        ) ==> c == d
}

/// IMPORT-2: 同じキーの行がある項目は、その行を更新する。行がないときだけ追加する。
pub open spec fn existing_rows_are_updated_and_only_new_keys_are_inserted(
    existing: Seq<MasterKey>,
    fetched: Seq<MasterKey>,
    changes: Seq<Change>,
) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> match #[trigger] changes[c] {
            Change::Insert { item } => forall|r: int|
                0 <= r < existing.len() ==> !same_key(existing[r], fetched[item as int]),
            Change::Update { row, item } => row < existing.len() && same_key(
                existing[row as int],
                fetched[item as int],
            ),
        }
}

/// The four rules above, together.
pub open spec fn changes_follow_the_import_rules(
    existing: Seq<MasterKey>,
    fetched: Seq<MasterKey>,
    changes: Seq<Change>,
) -> bool {
    &&& only_fetched_items_with_registrable_names_are_written(fetched, changes)
    &&& every_registrable_item_is_written(fetched, changes)
    &&& each_key_is_written_at_most_once(fetched, changes)
    &&& existing_rows_are_updated_and_only_new_keys_are_inserted(existing, fetched, changes)
}

/// Decides what to write for one kind of record.
// TRUSTED: planning stub, not implemented yet. pdd-prove removes this and proves the body.
#[verifier::external_body]
pub fn plan_changes(existing: &Vec<MasterKey>, fetched: &Vec<MasterKey>) -> (changes: Vec<Change>)
    requires
        no_two_rows_share_a_key(existing@),
    ensures
        changes_follow_the_import_rules(existing@, fetched@, changes@),
{
    unimplemented!()
}

} // verus!

#[cfg(test)]
mod spots {
    use super::*;
    use vstd::pervasive::runtime_assert;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// pdd_spot: a fetched key updates its row and leaves the other row alone.
    #[test]
    fn spot_updates_matching_row() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(MasterKey { scope: "w".to_owned(), name: "b".to_owned() });
        existing.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });

        // The solver has to see the letters to tell the two rows apart.
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("w");
            assert(existing@[0].name@[0] == 'b');
            assert(existing@[1].name@[0] == 'a');
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
            assert(same_key(existing@[1], fetched@[0]));
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Update { row, item } => runtime_assert(row == 1 && item == 0),
            _ => runtime_assert(false),
        }
    }

    /// pdd_spot: the same name in two works is two records.
    #[test]
    fn spot_same_name_in_two_scopes() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        fetched.push(MasterKey { scope: "x".to_owned(), name: "a".to_owned() });

        let changes = plan_changes(&existing, &fetched);
        proof {
            reveal_strlit("a");
            reveal_strlit("w");
            reveal_strlit("x");
            assert(fetched@[0].scope@[0] == 'w');
            assert(fetched@[1].scope@[0] == 'x');
            assert(has_a_registrable_name(fetched@[0]));
            assert(has_a_registrable_name(fetched@[1]));
            // Three writes of two keys would write one key twice.
            if changes@.len() >= 3 {
                let a = changes@[0].item_index();
                let b = changes@[1].item_index();
                let c = changes@[2].item_index();
                assert(a == b || a == c || b == c);
                assert(same_key(fetched@[a], fetched@[b]) || same_key(fetched@[a], fetched@[c])
                    || same_key(fetched@[b], fetched@[c]));
            }
            assert(changes@.len() == 2);
            assert(!same_key(fetched@[changes@[0].item_index()], fetched@[0])
                || !same_key(fetched@[changes@[1].item_index()], fetched@[0]));
        }
        runtime_assert(changes.len() == 2);
        match (changes[0], changes[1]) {
            (Change::Insert { item: first }, Change::Insert { item: second }) => {
                runtime_assert((first == 0 && second == 1) || (first == 1 && second == 0));
            },
            _ => runtime_assert(false),
        }
    }

    /// pdd_spot: two fetched records with one key give one insert.
    #[test]
    fn spot_duplicate_inserts_once() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });

        let changes = plan_changes(&existing, &fetched);
        proof {
            reveal_strlit("a");
            reveal_strlit("w");
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Insert { item } => runtime_assert(item == 0 || item == 1),
            _ => runtime_assert(false),
        }
    }

    /// pdd_spot: an empty name is skipped.
    #[test]
    fn spot_skips_empty_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "".to_owned() });

        let changes = plan_changes(&existing, &fetched);
        proof {
            reveal_strlit("");
            assert(fetched@[0].name@.len() == 0);
            if changes@.len() >= 1 {
                assert(has_a_registrable_name(fetched@[changes@[0].item_index()]));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_refute: the same name in another work is not dropped.
    #[cfg(pdd_refute = "name_alone_is_the_key")]
    #[test]
    fn refute_name_alone_is_the_key() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        fetched.push(MasterKey { scope: "x".to_owned(), name: "a".to_owned() });

        let changes = plan_changes(&existing, &fetched);
        runtime_assert(changes.len() == 1);
    }

    /// pdd_spot: a key that row 0 already has updates that row.
    #[test]
    fn spot_updates_row_zero() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        proof {
            reveal_strlit("a");
            reveal_strlit("w");
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
            assert(same_key(existing@[0], fetched@[0]));
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Update { row, item } => runtime_assert(row == 0 && item == 0),
            _ => runtime_assert(false),
        }
    }

    /// pdd_refute: an existing row is not inserted a second time.
    #[cfg(pdd_refute = "inserts_an_existing_row")]
    #[test]
    fn refute_inserts_an_existing_row() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        proof {
            reveal_strlit("a");
            reveal_strlit("w");
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
            assert(same_key(existing@[0], fetched@[0]));
        }
        match changes[0] {
            Change::Insert { .. } => runtime_assert(true),
            _ => runtime_assert(false),
        }
    }

    /// pdd_spot: the same name in another work is inserted.
    #[test]
    fn spot_inserts_when_only_the_name_matches() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "x".to_owned(), name: "a".to_owned() });
        proof {
            reveal_strlit("a");
            reveal_strlit("w");
            reveal_strlit("x");
            assert(fetched@[0].scope@[0] == 'x');
            assert(existing@[0].scope@[0] == 'w');
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Insert { item } => runtime_assert(item == 0),
            _ => runtime_assert(false),
        }
    }

    /// pdd_refute: a new key is not dropped.
    #[cfg(pdd_refute = "drops_a_new_key")]
    #[test]
    fn refute_drops_a_new_key() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "x".to_owned(), name: "a".to_owned() });
        proof {
            reveal_strlit("a");
            reveal_strlit("w");
            reveal_strlit("x");
            assert(fetched@[0].scope@[0] == 'x');
            assert(existing@[0].scope@[0] == 'w');
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_spot: a name of 200 characters is written.
    #[test]
    fn spot_writes_a_200_character_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned() });
        proof {
            reveal_strlit("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            reveal_strlit("w");
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_refute: a name of 200 characters is not skipped.
    #[cfg(pdd_refute = "skips_a_200_character_name")]
    #[test]
    fn refute_skips_a_200_character_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned() });
        proof {
            reveal_strlit("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            reveal_strlit("w");
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_spot: a name of 201 characters is skipped.
    #[test]
    fn spot_skips_a_201_character_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned() });
        proof {
            reveal_strlit("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            reveal_strlit("w");
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            if changes@.len() >= 1 {
                assert(has_a_registrable_name(fetched@[changes@[0].item_index()]));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_refute: a name of 201 characters is not written.
    #[cfg(pdd_refute = "writes_a_201_character_name")]
    #[test]
    fn refute_writes_a_201_character_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned() });
        proof {
            reveal_strlit("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            reveal_strlit("w");
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            if changes@.len() >= 1 {
                assert(has_a_registrable_name(fetched@[changes@[0].item_index()]));
            }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_refute: two records with one key are not written twice.
    #[cfg(pdd_refute = "writes_a_duplicate_twice")]
    #[test]
    fn refute_writes_a_duplicate_twice() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });

        let changes = plan_changes(&existing, &fetched);
        proof {
            reveal_strlit("a");
            reveal_strlit("w");
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
        }
        runtime_assert(changes.len() == 2);
    }

    /// pdd_refute: an empty name is not written.
    #[cfg(pdd_refute = "writes_an_empty_name")]
    #[test]
    fn refute_writes_an_empty_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "".to_owned() });

        let changes = plan_changes(&existing, &fetched);
        proof {
            reveal_strlit("");
            assert(fetched@[0].name@.len() == 0);
            if changes@.len() >= 1 {
                assert(has_a_registrable_name(fetched@[changes@[0].item_index()]));
            }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_refute: a fetched key is not left unwritten.
    #[cfg(pdd_refute = "leaves_a_fetched_key_unwritten")]
    #[test]
    fn refute_leaves_a_fetched_key_unwritten() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(MasterKey { scope: "w".to_owned(), name: "b".to_owned() });
        existing.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });
        let mut fetched: Vec<MasterKey> = Vec::new();
        fetched.push(MasterKey { scope: "w".to_owned(), name: "a".to_owned() });

        // The solver has to see the letters to tell the two rows apart.
        proof {
            reveal_strlit("a");
            reveal_strlit("b");
            reveal_strlit("w");
            assert(existing@[0].name@[0] == 'b');
            assert(existing@[1].name@[0] == 'a');
        }
        let changes = plan_changes(&existing, &fetched);
        proof {
            assert(has_a_registrable_name(fetched@[0]));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()], fetched@[changes@[1].item_index()]));
            }
            assert(same_key(existing@[1], fetched@[0]));
        }
        runtime_assert(changes.len() == 0);
    }

    } // verus!
}
