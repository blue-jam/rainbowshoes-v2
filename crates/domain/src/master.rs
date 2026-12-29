//! What an import of works, characters and groups writes.

// The approved signatures take `&Vec`, and the verified code builds lists with `push`.
#![allow(clippy::ptr_arg, clippy::vec_init_then_push)]

use vstd::hash_map::StringHashMap;
use vstd::prelude::*;

verus! {

/// What makes two records the same one. A work: an empty scope and its Wikidata ID. A character or
/// a group: its primary work's Wikidata ID and its normalized name.
#[verifier::external_derive]
#[derive(Clone)]
pub struct MasterKey {
    pub scope: String,
    pub id: String,
}

/// One fetched record: its identity, and the name people see.
#[verifier::external_derive]
#[derive(Clone)]
pub struct Record {
    pub key: MasterKey,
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
    a.scope@ == b.scope@ && a.id@ == b.id@
}

/// データベースの行は、キーが重ならない(一意制約が守る)。
pub open spec fn no_two_rows_share_a_key(rows: Seq<MasterKey>) -> bool {
    forall|i: int, j: int|
        0 <= i < rows.len() && 0 <= j < rows.len() && same_key(rows[i], rows[j]) ==> i == j
}

/// The texts of a list of strings.
pub open spec fn texts(list: Seq<String>) -> Seq<Seq<char>> {
    list.map_values(|s: String| s@)
}

/// The only scope a work can have: the empty one.
pub open spec fn root_scopes() -> Seq<Seq<char>> {
    seq![Seq::<char>::empty()]
}

/// IMPORT-4: 名前が 1〜200 文字で、ID が空でなく、所属先の作品がある項目だけを登録できる。
pub open spec fn is_writable(record: Record, parents: Seq<Seq<char>>) -> bool {
    &&& 1 <= record.name@.len() <= 200
    &&& 1 <= record.key.id@.len()
    &&& parents.contains(record.key.scope@)
}

/// Every change names a record that was fetched.
pub open spec fn every_change_names_a_fetched_item(
    fetched: Seq<Record>,
    changes: Seq<Change>,
) -> bool {
    forall|c: int| 0 <= c < changes.len() ==> 0 <= #[trigger] changes[c].item_index()
        < fetched.len()
}

/// IMPORT-4: 書き込むのは、取得した項目のうち、登録できるものだけ。
pub open spec fn only_writable_items_are_written(
    fetched: Seq<Record>,
    parents: Seq<Seq<char>>,
    changes: Seq<Change>,
) -> bool {
    &&& every_change_names_a_fetched_item(fetched, changes)
    &&& forall|c: int|
        0 <= c < changes.len() ==> is_writable(fetched[#[trigger] changes[c].item_index()], parents)
}

/// 登録できる項目のキーは、すべて書き込まれる。
pub open spec fn every_writable_key_is_written(
    fetched: Seq<Record>,
    parents: Seq<Seq<char>>,
    changes: Seq<Change>,
) -> bool {
    forall|i: int|
        0 <= i < fetched.len() && is_writable(#[trigger] fetched[i], parents) ==> exists|c: int|
            0 <= c < changes.len() && same_key(
                #[trigger] fetched[changes[c].item_index()].key,
                fetched[i].key,
            )
}

/// IMPORT-5: 同じキーへの書き込みは1回だけ。
pub open spec fn each_key_is_written_at_most_once(
    fetched: Seq<Record>,
    changes: Seq<Change>,
) -> bool {
    forall|c: int, d: int|
        #![trigger changes[c], changes[d]]
        0 <= c < changes.len() && 0 <= d < changes.len() && same_key(
            fetched[changes[c].item_index()].key,
            fetched[changes[d].item_index()].key,
        ) ==> c == d
}

/// IMPORT-6: 同じキーの項目が複数あるときは、登録できる項目のうち、先に並ぶ(優先する出典の)ものを
/// 書き込む。
pub open spec fn the_first_writable_item_of_a_key_is_written(
    fetched: Seq<Record>,
    parents: Seq<Seq<char>>,
    changes: Seq<Change>,
) -> bool {
    forall|c: int, i: int|
        #![trigger changes[c], fetched[i]]
        0 <= c < changes.len() && 0 <= i < changes[c].item_index() && is_writable(
            fetched[i],
            parents,
        ) ==> !same_key(fetched[i].key, fetched[changes[c].item_index()].key)
}

/// IMPORT-2: 同じキーの行がある項目は、その行を更新する。行がないときだけ追加する。
pub open spec fn existing_rows_are_updated_and_only_new_keys_are_inserted(
    existing: Seq<MasterKey>,
    fetched: Seq<Record>,
    changes: Seq<Change>,
) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> match #[trigger] changes[c] {
            Change::Insert { item } => forall|r: int|
                0 <= r < existing.len() ==> !same_key(
                    #[trigger] existing[r],
                    fetched[item as int].key,
                ),
            Change::Update { row, item } => row < existing.len() && same_key(
                existing[row as int],
                fetched[item as int].key,
            ),
        }
}

/// The rules above, together.
pub open spec fn changes_follow_the_import_rules(
    existing: Seq<MasterKey>,
    fetched: Seq<Record>,
    parents: Seq<Seq<char>>,
    changes: Seq<Change>,
) -> bool {
    &&& only_writable_items_are_written(fetched, parents, changes)
    &&& every_writable_key_is_written(fetched, parents, changes)
    &&& each_key_is_written_at_most_once(fetched, changes)
    &&& the_first_writable_item_of_a_key_is_written(fetched, parents, changes)
    &&& existing_rows_are_updated_and_only_new_keys_are_inserted(existing, fetched, changes)
}

/// The IDs of the works that have a row once the work changes are saved.
pub open spec fn works_after_saving(
    existing: Seq<MasterKey>,
    fetched: Seq<Record>,
    changes: Seq<Change>,
) -> Seq<Seq<char>> {
    existing.map_values(|k: MasterKey| k.id@) + changes.map_values(
        |c: Change| fetched[c.item_index()].key.id@,
    )
}

/// The two lists hold the same texts, in any order.
pub open spec fn holds_the_same_texts(a: Seq<Seq<char>>, b: Seq<Seq<char>>) -> bool {
    forall|t: Seq<char>| a.contains(t) <==> b.contains(t)
}

/// 返すのは、保存後に行がある作品の ID の全部で、それ以外は含まない。
pub open spec fn lists_exactly_the_works_after_saving(
    existing: Seq<MasterKey>,
    fetched: Seq<Record>,
    changes: Seq<Change>,
    ids: Seq<String>,
) -> bool {
    holds_the_same_texts(texts(ids), works_after_saving(existing, fetched, changes))
}

/// 作品の所属先は、空のスコープだけ。
pub open spec fn is_the_root_scope_alone(scopes: Seq<String>) -> bool {
    texts(scopes) == root_scopes()
}

pub fn root_scope() -> (scopes: Vec<String>)
    ensures
        is_the_root_scope_alone(scopes@),
{
    let mut scopes: Vec<String> = Vec::new();
    scopes.push(String::new());
    assert(texts(scopes@) =~= root_scopes());
    scopes
}

pub fn work_ids(existing: &Vec<MasterKey>, fetched: &Vec<Record>, changes: &Vec<Change>) -> (ids: Vec<
    String,
>)
    requires
        every_change_names_a_fetched_item(fetched@, changes@),
    ensures
        lists_exactly_the_works_after_saving(existing@, fetched@, changes@, ids@),
{
    let ghost all = works_after_saving(existing@, fetched@, changes@);
    let mut ids: Vec<String> = Vec::new();
    let mut r: usize = 0;
    while r < existing.len()
        invariant
            r <= existing.len(),
            ids@.len() == r,
            forall|k: int| 0 <= k < r ==> (#[trigger] ids@[k])@ == existing@[k].id@,
        decreases existing.len() - r,
    {
        ids.push(existing[r].id.clone());
        r += 1;
    }
    let mut c: usize = 0;
    while c < changes.len()
        invariant
            c <= changes.len(),
            every_change_names_a_fetched_item(fetched@, changes@),
            ids@.len() == existing@.len() + c,
            forall|k: int| 0 <= k < existing@.len() ==> (#[trigger] ids@[k])@ == existing@[k].id@,
            forall|k: int|
                0 <= k < c ==> (#[trigger] ids@[existing@.len() + k])@
                    == fetched@[changes@[k].item_index()].key.id@,
        decreases changes.len() - c,
    {
        assert(0 <= changes@[c as int].item_index() < fetched@.len());
        let item = match changes[c] {
            Change::Insert { item } => item,
            Change::Update { item, .. } => item,
        };
        ids.push(fetched[item].key.id.clone());
        c += 1;
    }
    assert(texts(ids@) =~= all) by {
        assert forall|k: int| 0 <= k < ids@.len() implies texts(ids@)[k] == all[k] by {
            if k >= existing@.len() {
                assert(ids@[existing@.len() + (k - existing@.len())]@ == ids@[k]@);
            }
        }
    }
    ids
}

/// Keys, findable by their ID. Within one ID there are only as many keys as works that share it.
struct KeyIndex {
    keys: Vec<MasterKey>,
    by_id: StringHashMap<Vec<usize>>,
}

/// The index is consistent with the list of keys it was built from.
spec fn is_a_sound_index(index: KeyIndex) -> bool {
    &&& index.by_id.well_formed()
    &&& forall|id: Seq<char>, j: int|
        #![trigger index.by_id@[id]@[j]]
        index.by_id@.contains_key(id) && 0 <= j < index.by_id@[id]@.len() ==> {
            &&& index.by_id@[id]@[j] < index.keys@.len()
            &&& index.keys@[index.by_id@[id]@[j] as int].id@ == id
        }
    &&& forall|p: int|
        0 <= p < index.keys@.len() ==> {
            &&& index.by_id@.contains_key((#[trigger] index.keys@[p]).id@)
            &&& index.by_id@[index.keys@[p].id@]@.contains(p as usize)
        }
}

/// The index is sound and holds no key yet.
spec fn is_an_empty_index(index: KeyIndex) -> bool {
    is_a_sound_index(index) && index.keys@.len() == 0
}

/// The index stays sound and gains exactly that key at the end.
spec fn holds_one_more_key(before: KeyIndex, after: KeyIndex, key: MasterKey) -> bool {
    &&& is_a_sound_index(after)
    &&& after.keys@.len() == before.keys@.len() + 1
    &&& forall|p: int| 0 <= p < before.keys@.len() ==> #[trigger] after.keys@[p] == before.keys@[p]
    &&& same_key(after.keys@[before.keys@.len() as int], key)
}

/// A position is returned exactly when the key is there, and it holds that key.
spec fn finds_the_key_if_it_is_there(
    index: KeyIndex,
    key: MasterKey,
    found: Option<usize>,
) -> bool {
    match found {
        Some(p) => p < index.keys@.len() && same_key(index.keys@[p as int], key),
        None => forall|p: int|
            0 <= p < index.keys@.len() ==> !same_key(#[trigger] index.keys@[p], key),
    }
}

impl KeyIndex {
    fn new() -> (index: Self)
        ensures
            is_an_empty_index(index),
    {
        KeyIndex { keys: Vec::new(), by_id: StringHashMap::new() }
    }

    fn push(&mut self, key: &MasterKey)
        requires
            is_a_sound_index(*old(self)),
        ensures
            holds_one_more_key(*old(self), *final(self), *key),
    {
        let ghost before = *self;
        let position = self.keys.len();
        let mut bucket: Vec<usize> = Vec::new();
        if let Some(old_bucket) = self.by_id.get(key.id.as_str()) {
            let mut j: usize = 0;
            while j < old_bucket.len()
                invariant
                    j <= old_bucket.len(),
                    bucket@ =~= old_bucket@.take(j as int),
                decreases old_bucket.len() - j,
            {
                bucket.push(old_bucket[j]);
                j += 1;
            }
            assert(bucket@ =~= old_bucket@);
        }
        let ghost copied = bucket@;
        bucket.push(position);
        self.keys.push(MasterKey { scope: key.scope.clone(), id: key.id.clone() });
        self.by_id.insert(key.id.clone(), bucket);
        assert forall|id: Seq<char>, j: int|
            #![trigger self.by_id@[id]@[j]]
            self.by_id@.contains_key(id) && 0 <= j < self.by_id@[id]@.len() implies {
            &&& self.by_id@[id]@[j] < self.keys@.len()
            &&& self.keys@[self.by_id@[id]@[j] as int].id@ == id
        } by {
            if id == key.id@ {
                if j < copied.len() {
                    assert(before.by_id@[id]@[j] == self.by_id@[id]@[j]);
                }
            } else {
                assert(before.by_id@[id]@[j] == self.by_id@[id]@[j]);
            }
        }
        assert forall|p: int| 0 <= p < self.keys@.len() implies {
            &&& self.by_id@.contains_key((#[trigger] self.keys@[p]).id@)
            &&& self.by_id@[self.keys@[p].id@]@.contains(p as usize)
        } by {
            let id = self.keys@[p].id@;
            if p < position {
                assert(before.keys@[p] == self.keys@[p]);
                if id == key.id@ {
                    let j = choose|j: int|
                        0 <= j < before.by_id@[id]@.len() && before.by_id@[id]@[j] == p as usize;
                    assert(self.by_id@[id]@[j] == p as usize);
                }
            } else {
                assert(self.by_id@[id]@[copied.len() as int] == p as usize);
            }
        }
    }

    fn find(&self, key: &MasterKey) -> (found: Option<usize>)
        requires
            is_a_sound_index(*self),
        ensures
            finds_the_key_if_it_is_there(*self, *key, found),
    {
        match self.by_id.get(key.id.as_str()) {
            Some(bucket) => {
                let mut j: usize = 0;
                while j < bucket.len()
                    invariant
                        is_a_sound_index(*self),
                        j <= bucket.len(),
                        self.by_id@.contains_key(key.id@),
                        *bucket == self.by_id@[key.id@],
                        forall|k: int|
                            0 <= k < j ==> !same_key(self.keys@[#[trigger] bucket@[k] as int], *key),
                    decreases bucket.len() - j,
                {
                    let p = bucket[j];
                    assert(self.by_id@[key.id@]@[j as int] == p);
                    if self.keys[p].scope == key.scope {
                        return Some(p);
                    }
                    j += 1;
                }
                assert forall|p: int| 0 <= p < self.keys@.len() implies !same_key(
                    #[trigger] self.keys@[p],
                    *key,
                ) by {
                    // A position in the list fits in a `usize`, so the cast below is exact.
                    assert(self.keys@.len() == self.keys.len());
                    if self.keys@[p].id@ == key.id@ {
                        assert(bucket@.contains(p as usize));
                        let k = choose|k: int| 0 <= k < bucket@.len() && bucket@[k] == p as usize;
                        assert(!same_key(self.keys@[bucket@[k] as int], *key));
                    }
                }
                None
            },
            None => None,
        }
    }
}

/// The set holds exactly the texts of the list.
spec fn is_the_set_of(set: StringHashMap<bool>, list: Seq<String>) -> bool {
    &&& set.well_formed()
    &&& forall|t: Seq<char>| #[trigger] set@.contains_key(t) <==> texts(list).contains(t)
}

fn set_of(list: &Vec<String>) -> (set: StringHashMap<bool>)
    ensures
        is_the_set_of(set, list@),
{
    let mut set: StringHashMap<bool> = StringHashMap::new();
    let mut i: usize = 0;
    while i < list.len()
        invariant
            i <= list.len(),
            set.well_formed(),
            forall|t: Seq<char>| #[trigger]
                set@.contains_key(t) <==> exists|k: int| 0 <= k < i && texts(list@)[k] == t,
        decreases list.len() - i,
    {
        let ghost before = set@;
        set.insert(list[i].clone(), true);
        assert forall|t: Seq<char>| #[trigger]
            set@.contains_key(t) <==> exists|k: int| 0 <= k < i + 1 && texts(list@)[k] == t by {
            assert(texts(list@)[i as int] == list@[i as int]@);
            if t != list@[i as int]@ {
                assert(set@.contains_key(t) == before.contains_key(t));
            }
        }
        i += 1;
    }
    set
}

/// Every position of `written` names the fetched item of the change at the same position.
spec fn written_keys_match_the_changes(
    written: KeyIndex,
    fetched: Seq<Record>,
    changes: Seq<Change>,
) -> bool {
    &&& written.keys@.len() == changes.len()
    &&& forall|c: int|
        0 <= c < changes.len() ==> same_key(
            #[trigger] written.keys@[c],
            fetched[changes[c].item_index()].key,
        )
}

/// Every writable item before `end` has a change with its key.
spec fn every_writable_key_before_is_written(
    fetched: Seq<Record>,
    parents: Seq<Seq<char>>,
    changes: Seq<Change>,
    end: int,
) -> bool {
    forall|i: int|
        0 <= i < end && is_writable(#[trigger] fetched[i], parents) ==> exists|c: int|
            0 <= c < changes.len() && same_key(
                #[trigger] fetched[changes[c].item_index()].key,
                fetched[i].key,
            )
}

/// Decides what to write for one kind of record.
pub fn plan_changes(existing: &Vec<MasterKey>, fetched: &Vec<Record>, parents: &Vec<String>) -> (changes:
    Vec<Change>)
    requires
        no_two_rows_share_a_key(existing@),
    ensures
        changes_follow_the_import_rules(existing@, fetched@, texts(parents@), changes@),
{
    let ghost parent_texts = texts(parents@);
    let known_parents = set_of(parents);
    let mut rows = KeyIndex::new();
    let mut r: usize = 0;
    while r < existing.len()
        invariant
            r <= existing.len(),
            is_a_sound_index(rows),
            rows.keys@.len() == r,
            forall|k: int| 0 <= k < r ==> same_key(#[trigger] rows.keys@[k], existing@[k]),
        decreases existing.len() - r,
    {
        rows.push(&existing[r]);
        r += 1;
    }
    let mut written = KeyIndex::new();
    let mut changes: Vec<Change> = Vec::new();
    let mut i: usize = 0;
    while i < fetched.len()
        invariant
            i <= fetched.len(),
            parent_texts == texts(parents@),
            is_the_set_of(known_parents, parents@),
            is_a_sound_index(rows),
            rows.keys@.len() == existing@.len(),
            forall|k: int|
                0 <= k < existing@.len() ==> same_key(#[trigger] rows.keys@[k], existing@[k]),
            is_a_sound_index(written),
            written_keys_match_the_changes(written, fetched@, changes@),
            forall|c: int| 0 <= c < changes@.len() ==> #[trigger] changes@[c].item_index() < i,
            only_writable_items_are_written(fetched@, parent_texts, changes@),
            every_writable_key_before_is_written(fetched@, parent_texts, changes@, i as int),
            each_key_is_written_at_most_once(fetched@, changes@),
            the_first_writable_item_of_a_key_is_written(fetched@, parent_texts, changes@),
            existing_rows_are_updated_and_only_new_keys_are_inserted(existing@, fetched@, changes@),
        decreases fetched.len() - i,
    {
        let record = &fetched[i];
        let length = record.name.as_str().unicode_len();
        let writable = 1 <= length && length <= 200 && record.key.id.as_str().unicode_len() >= 1
            && known_parents.contains_key(record.key.scope.as_str());
        assert(writable == is_writable(fetched@[i as int], parent_texts));
        let ghost before = changes@;
        let ghost written_before = written;
        if writable {
            match written.find(&record.key) {
                Some(_c) => {
                    assert(same_key(
                        fetched@[changes@[_c as int].item_index()].key,
                        fetched@[i as int].key,
                    )) by {
                        assert(same_key(written.keys@[_c as int], fetched@[changes@[_c as int].item_index()].key));
                    }
                },
                None => {
                    let change = match rows.find(&record.key) {
                        Some(row) => {
                            assert(same_key(rows.keys@[row as int], existing@[row as int]));
                            Change::Update { row, item: i }
                        },
                        None => {
                            assert forall|k: int| 0 <= k < existing@.len() implies !same_key(
                                #[trigger] existing@[k],
                                fetched@[i as int].key,
                            ) by {
                                assert(same_key(rows.keys@[k], existing@[k]));
                            }
                            Change::Insert { item: i }
                        },
                    };
                    changes.push(change);
                    written.push(&record.key);
                    // No earlier change or writable item has this key.
                    assert forall|c: int| 0 <= c < before.len() implies !same_key(
                        #[trigger] fetched@[before[c].item_index()].key,
                        fetched@[i as int].key,
                    ) by {
                        assert(same_key(written_before.keys@[c], fetched@[before[c].item_index()].key));
                    }
                    assert forall|k: int|
                        0 <= k < i && is_writable(#[trigger] fetched@[k], parent_texts) implies !same_key(
                        fetched@[k].key,
                        fetched@[i as int].key,
                    ) by {
                        let c = choose|c: int|
                            0 <= c < before.len() && same_key(
                                #[trigger] fetched@[before[c].item_index()].key,
                                fetched@[k].key,
                            );
                        assert(same_key(fetched@[before[c].item_index()].key, fetched@[k].key));
                    }
                    assert(changes@[before.len() as int].item_index() == i);
                    assert forall|c: int| 0 <= c < changes@.len() implies same_key(
                        #[trigger] written.keys@[c],
                        fetched@[changes@[c].item_index()].key,
                    ) by {
                        if c < before.len() {
                            assert(same_key(written_before.keys@[c], fetched@[before[c].item_index()].key));
                        }
                    }
                },
            }
        }
        assert forall|k: int|
            0 <= k < i + 1 && is_writable(#[trigger] fetched@[k], parent_texts) implies exists|c: int|
            0 <= c < changes@.len() && same_key(
                #[trigger] fetched@[changes@[c].item_index()].key,
                fetched@[k].key,
            ) by {
            if k < i {
                let c = choose|c: int|
                    0 <= c < before.len() && same_key(
                        #[trigger] fetched@[before[c].item_index()].key,
                        fetched@[k].key,
                    );
                assert(changes@[c] == before[c]);
            } else if changes@.len() > before.len() {
                assert(same_key(
                    fetched@[changes@[before.len() as int].item_index()].key,
                    fetched@[k].key,
                ));
            } else {
                let c = choose|c: int|
                    0 <= c < changes@.len() && same_key(
                        #[trigger] fetched@[changes@[c].item_index()].key,
                        fetched@[k].key,
                    );
            }
        }
        i += 1;
    }
    changes
}

} // verus!

#[cfg(test)]
// The approved examples stay as written, in the forms Verus reads.
#[allow(clippy::len_zero)]
mod spots {
    use super::*;
    use vstd::pervasive::runtime_assert;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    fn key(scope: &str, id: &str) -> (k: MasterKey)
        ensures
            is_the_key(k, scope@, id@),
    {
        MasterKey { scope: scope.to_owned(), id: id.to_owned() }
    }

    fn record(scope: &str, id: &str, name: &str) -> (r: Record)
        ensures
            is_the_key(r.key, scope@, id@),
            has_the_name(r, name@),
    {
        Record { key: key(scope, id), name: name.to_owned() }
    }

    spec fn is_the_key(k: MasterKey, scope: Seq<char>, id: Seq<char>) -> bool {
        k.scope@ == scope && k.id@ == id
    }

    spec fn has_the_name(r: Record, name: Seq<char>) -> bool {
        r.name@ == name
    }

    /// pdd_spot: a fetched key updates its row and leaves the other row alone.
    #[test]
    fn spot_updates_the_matching_row() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(key("w", "b"));
        existing.push(key("w", "a"));
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("b");
            reveal_strlit("a");
            reveal_strlit("A");
            assert(existing@[0].id@[0] == 'b');
            assert(existing@[1].id@[0] == 'a');
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
            assert(same_key(existing@[1], fetched@[0].key));
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Update { row, item } => runtime_assert(row == 1 && item == 0),
            _ => runtime_assert(false),
        }
    }

    /// pdd_refute: a fetched key is not left unwritten.
    #[cfg(pdd_refute = "leaves_a_fetched_key_unwritten")]
    #[test]
    fn refute_leaves_a_fetched_key_unwritten() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(key("w", "b"));
        existing.push(key("w", "a"));
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("b");
            reveal_strlit("a");
            reveal_strlit("A");
            assert(existing@[0].id@[0] == 'b');
            assert(existing@[1].id@[0] == 'a');
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
            assert(same_key(existing@[1], fetched@[0].key));
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_spot: a key that row 0 already has updates that row.
    #[test]
    fn spot_updates_row_zero() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(key("w", "a"));
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("A");
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
            assert(same_key(existing@[0], fetched@[0].key));
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Update { row, item } => runtime_assert(row == 0 && item == 0),
            _ => runtime_assert(false),
        }
    }

    /// pdd_refute: an existing row is not left as it was.
    #[cfg(pdd_refute = "inserts_nothing_new_over_a_row")]
    #[test]
    fn refute_inserts_nothing_new_over_a_row() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(key("w", "a"));
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("A");
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
            assert(same_key(existing@[0], fetched@[0].key));
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_spot: the same ID under another work is a new record.
    #[test]
    fn spot_inserts_when_only_the_id_matches() {
        let mut existing: Vec<MasterKey> = Vec::new();
        existing.push(key("v", "a"));
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("v");
            reveal_strlit("a");
            reveal_strlit("A");
            assert(existing@[0].scope@[0] == 'v');
            assert(fetched@[0].key.scope@[0] == 'w');
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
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
        existing.push(key("v", "a"));
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("v");
            reveal_strlit("a");
            reveal_strlit("A");
            assert(existing@[0].scope@[0] == 'v');
            assert(fetched@[0].key.scope@[0] == 'w');
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_spot: of two records with one key, the earlier one is written, once.
    #[test]
    fn spot_first_record_of_a_key_wins() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "A"));
        fetched.push(record("w", "a", "B"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("A");
            reveal_strlit("B");
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            assert(texts(parents@).contains(fetched@[1].key.scope@));
            assert(is_writable(fetched@[1], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
            if changes@.len() >= 1 {
                assert(changes@[0].item_index() == 0 || !same_key(fetched@[0].key, fetched@[changes@[0].item_index()].key));
            }
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Insert { item } => runtime_assert(item == 0),
            _ => runtime_assert(false),
        }
    }

    /// pdd_refute: the later record is not the one written.
    #[cfg(pdd_refute = "writes_the_later_record")]
    #[test]
    fn refute_writes_the_later_record() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "A"));
        fetched.push(record("w", "a", "B"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("A");
            reveal_strlit("B");
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            assert(texts(parents@).contains(fetched@[1].key.scope@));
            assert(is_writable(fetched@[1], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
            if changes@.len() >= 1 {
                assert(changes@[0].item_index() == 0 || !same_key(fetched@[0].key, fetched@[changes@[0].item_index()].key));
            }
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Insert { item } => runtime_assert(item == 1),
            _ => runtime_assert(false),
        }
    }

    /// pdd_spot: an empty name is not written.
    #[test]
    fn spot_skips_an_empty_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", ""));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("");
            assert(fetched@[0].name@.len() == 0);
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_refute: an empty name is never written.
    #[cfg(pdd_refute = "writes_an_empty_name")]
    #[test]
    fn refute_writes_an_empty_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", ""));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("");
            assert(fetched@[0].name@.len() == 0);
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_spot: a record without an ID is not written.
    #[test]
    fn spot_skips_an_empty_id() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("");
            reveal_strlit("A");
            assert(fetched@[0].key.id@.len() == 0);
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_refute: an empty ID is never written.
    #[cfg(pdd_refute = "writes_an_empty_id")]
    #[test]
    fn refute_writes_an_empty_id() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("");
            reveal_strlit("A");
            assert(fetched@[0].key.id@.len() == 0);
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_spot: a record whose work has no row is not written.
    #[test]
    fn spot_skips_a_record_of_an_unknown_work() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("v", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("v");
            reveal_strlit("a");
            reveal_strlit("A");
            assert(fetched@[0].key.scope@[0] == 'v');
            assert(texts(parents@) =~= seq!["w"@]);
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_refute: an orphan is never written.
    #[cfg(pdd_refute = "writes_an_orphan")]
    #[test]
    fn refute_writes_an_orphan() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("v", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("v");
            reveal_strlit("a");
            reveal_strlit("A");
            assert(fetched@[0].key.scope@[0] == 'v');
            assert(texts(parents@) =~= seq!["w"@]);
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_spot: a name of 200 characters is written.
    #[test]
    fn spot_writes_a_200_character_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_refute: a name of 200 characters is not skipped.
    #[cfg(pdd_refute = "skips_a_200_character_name")]
    #[test]
    fn refute_skips_a_200_character_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[0].key.scope@));
            assert(is_writable(fetched@[0], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_spot: a name of 201 characters is skipped.
    #[test]
    fn spot_skips_a_201_character_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 0);
    }

    /// pdd_refute: a name of 201 characters is never written.
    #[cfg(pdd_refute = "writes_a_201_character_name")]
    #[test]
    fn refute_writes_a_201_character_name() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
            assert(texts(parents@)[0] == "w"@);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 1);
    }

    /// pdd_spot: an earlier record that cannot be written gives way to the next one.
    #[test]
    fn spot_an_unwritable_record_does_not_win() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", ""));
        fetched.push(record("w", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("A");
            reveal_strlit("");
            assert(texts(parents@)[0] == "w"@);
            assert(fetched@[0].name@.len() == 0);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[1].key.scope@));
            assert(is_writable(fetched@[1], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Insert { item } => runtime_assert(item == 1),
            _ => runtime_assert(false),
        }
    }

    /// pdd_refute: the unwritable record is not the one written.
    #[cfg(pdd_refute = "writes_the_unwritable_record")]
    #[test]
    fn refute_writes_the_unwritable_record() {
        let existing: Vec<MasterKey> = Vec::new();
        let mut fetched: Vec<Record> = Vec::new();
        fetched.push(record("w", "a", ""));
        fetched.push(record("w", "a", "A"));
        let mut parents: Vec<String> = Vec::new();
        parents.push("w".to_owned());
        proof {
            reveal_strlit("w");
            reveal_strlit("a");
            reveal_strlit("A");
            reveal_strlit("");
            assert(texts(parents@)[0] == "w"@);
            assert(fetched@[0].name@.len() == 0);
        }
        let changes = plan_changes(&existing, &fetched, &parents);
        proof {
            assert(texts(parents@).contains(fetched@[1].key.scope@));
            assert(is_writable(fetched@[1], texts(parents@)));
            if changes@.len() >= 2 {
                assert(same_key(fetched@[changes@[0].item_index()].key, fetched@[changes@[1].item_index()].key));
            }
            if changes@.len() >= 1 {
                assert(is_writable(fetched@[changes@[0].item_index()], texts(parents@)));
            }
        }
        runtime_assert(changes.len() == 1);
        match changes[0] {
            Change::Insert { item } => runtime_assert(item == 0),
            _ => runtime_assert(false),
        }
    }

    } // verus!
}
