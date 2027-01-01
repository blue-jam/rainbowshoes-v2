//! Evaluation bucket resolution and evaluation dataset page selection (plans/m3-review.md).

// The planned signatures take `&Vec`, as the rest of the verified code does.
#![allow(clippy::ptr_arg)]

use vstd::prelude::*;

verus! {

/// FNV-1a 64-bit offset basis (RFC 9562 UUID 16-byte big-endian hashing).
pub const FNV1A_64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a 64-bit prime.
pub const FNV1A_64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Maximum number of evaluation records returned in one page.
pub const MAX_EVALUATION_LIMIT: usize = 500;

/// Threshold of total products per work for the `popular` automatic bucket.
pub const POPULAR_WORK_PRODUCT_THRESHOLD: u64 = 20;

/// Percentage threshold (`hash % 100 < 20`) for the `exclude_from_training` automatic bucket.
pub const EXCLUDE_FROM_TRAINING_HASH_PERCENT: u64 = 20;

/// RFC 9562 big-endian 16-byte representation of a work UUID (`Uuid::as_bytes()`).
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkIdBytes {
    pub bytes: [u8; 16],
}

/// Review state of a product in `product_reviews` (absent rows are treated as `Pending`).
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewStatus {
    Pending,
    Completed,
}

/// Evaluation bucket assigned to a work.
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvaluationBucket {
    Popular,
    FewShot,
    ExcludeFromTraining,
}

/// Whether a work's bucket came from the automatic rule or a manual override.
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BucketSource {
    Auto,
    Manual,
}

/// Optional filter parameter on `GET /api/v1/admin/evaluation/records`.
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvaluationBucketFilter {
    Any,
    Bucket(EvaluationBucket),
    NoWork,
}

/// Resolved bucket and source for a product (`None`/`None` when `work_id` is `None`).
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedWorkBucket {
    pub bucket: Option<EvaluationBucket>,
    pub source: Option<BucketSource>,
}

/// Manual bucket override row from `evaluation_buckets`.
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManualWorkBucket {
    pub work_id: WorkIdBytes,
    pub bucket: EvaluationBucket,
}

/// Total product count for a work in `products`.
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkProductCount {
    pub work_id: WorkIdBytes,
    pub product_count: u64,
}

/// Minimal product information needed to decide evaluation inclusion and paging.
/// `product_id` is the RFC 9562 big-endian 128-bit UUID value (`u128::from_be_bytes`).
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvaluationCandidateProduct {
    pub product_id: u128,
    pub work_id: Option<WorkIdBytes>,
    pub status: ReviewStatus,
}

/// Validated query specification for `GET /api/v1/admin/evaluation/records`.
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvaluationRecordsQuerySpec {
    pub cursor: Option<u128>,
    pub limit: usize,
    pub bucket: EvaluationBucketFilter,
}

/// One selected item in an evaluation records page.
#[verifier::external_derive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvaluationSelectedProduct {
    pub product_id: u128,
    pub work_id: Option<WorkIdBytes>,
    pub resolved: ResolvedWorkBucket,
    /// Index into the input `products` slice.
    pub source_index: usize,
}

/// Selected page and next cursor returned by `select_evaluation_records_page`.
#[verifier::external_derive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationRecordsPage {
    pub items: Vec<EvaluationSelectedProduct>,
    pub next_cursor: Option<u128>,
}

/// Single step of FNV-1a 64-bit hashing.
pub open spec fn fnv1a_64_step(hash: u64, byte: u8) -> u64 {
    let xored: u64 = hash ^ (byte as u64);
    (((xored as nat) * (FNV1A_64_PRIME as nat)) % 0x1_0000_0000_0000_0000nat) as u64
}

/// FNV-1a 64-bit hash of the 16 big-endian bytes of a work UUID.
#[verifier::opaque]
pub open spec fn fnv1a_64_work_id(work_id: WorkIdBytes) -> u64 {
    let h0 = fnv1a_64_step(FNV1A_64_OFFSET_BASIS, work_id.bytes[0]);
    let h1 = fnv1a_64_step(h0, work_id.bytes[1]);
    let h2 = fnv1a_64_step(h1, work_id.bytes[2]);
    let h3 = fnv1a_64_step(h2, work_id.bytes[3]);
    let h4 = fnv1a_64_step(h3, work_id.bytes[4]);
    let h5 = fnv1a_64_step(h4, work_id.bytes[5]);
    let h6 = fnv1a_64_step(h5, work_id.bytes[6]);
    let h7 = fnv1a_64_step(h6, work_id.bytes[7]);
    let h8 = fnv1a_64_step(h7, work_id.bytes[8]);
    let h9 = fnv1a_64_step(h8, work_id.bytes[9]);
    let h10 = fnv1a_64_step(h9, work_id.bytes[10]);
    let h11 = fnv1a_64_step(h10, work_id.bytes[11]);
    let h12 = fnv1a_64_step(h11, work_id.bytes[12]);
    let h13 = fnv1a_64_step(h12, work_id.bytes[13]);
    let h14 = fnv1a_64_step(h13, work_id.bytes[14]);
    fnv1a_64_step(h14, work_id.bytes[15])
}

/// Automatic bucket rule when no manual override exists.
pub open spec fn auto_work_bucket(work_id: WorkIdBytes, product_count: u64) -> EvaluationBucket {
    if fnv1a_64_work_id(work_id) % 100 < EXCLUDE_FROM_TRAINING_HASH_PERCENT {
        EvaluationBucket::ExcludeFromTraining
    } else if product_count >= POPULAR_WORK_PRODUCT_THRESHOLD {
        EvaluationBucket::Popular
    } else {
        EvaluationBucket::FewShot
    }
}

/// Look up the manual bucket override for `work_id`, if present.
pub open spec fn find_manual_bucket(
    work_id: WorkIdBytes,
    manual_buckets: Seq<ManualWorkBucket>,
) -> Option<EvaluationBucket>
    decreases manual_buckets.len(),
{
    if manual_buckets.len() == 0 {
        None
    } else if manual_buckets[0].work_id == work_id {
        Some(manual_buckets[0].bucket)
    } else {
        find_manual_bucket(work_id, manual_buckets.skip(1))
    }
}

/// Look up the total product count for `work_id`, defaulting to 0 when absent.
pub open spec fn find_work_product_count(
    work_id: WorkIdBytes,
    work_counts: Seq<WorkProductCount>,
) -> u64
    decreases work_counts.len(),
{
    if work_counts.len() == 0 {
        0
    } else if work_counts[0].work_id == work_id {
        work_counts[0].product_count
    } else {
        find_work_product_count(work_id, work_counts.skip(1))
    }
}

/// Expected bucket resolution for an optional `work_id`.
pub open spec fn expected_resolved_work_bucket(
    work_id: Option<WorkIdBytes>,
    manual_buckets: Seq<ManualWorkBucket>,
    work_counts: Seq<WorkProductCount>,
) -> ResolvedWorkBucket {
    match work_id {
        None => ResolvedWorkBucket { bucket: None, source: None },
        Some(wid) => match find_manual_bucket(wid, manual_buckets) {
            Some(bucket) => ResolvedWorkBucket {
                bucket: Some(bucket),
                source: Some(BucketSource::Manual),
            },
            None => ResolvedWorkBucket {
                bucket: Some(auto_work_bucket(wid, find_work_product_count(wid, work_counts))),
                source: Some(BucketSource::Auto),
            },
        },
    }
}

/// Note: 入力の手動バケット上書き列が `work_id` ごとに重複しない。
pub open spec fn manual_buckets_are_unique_by_work_id(
    manual_buckets: Seq<ManualWorkBucket>,
) -> bool {
    forall|i: int, j: int|
        0 <= i < j < manual_buckets.len() ==> (#[trigger] manual_buckets[i]).work_id
            != (#[trigger] manual_buckets[j]).work_id
}

/// Note: 入力の作品別商品数列が `work_id` ごとに重複しない。
pub open spec fn work_counts_are_unique_by_work_id(work_counts: Seq<WorkProductCount>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < work_counts.len() ==> (#[trigger] work_counts[i]).work_id
            != (#[trigger] work_counts[j]).work_id
}

/// Note: `work_id` が None なら null、手動指定があれば manual、なければ FNV-1a と商品数(未収録時 0)の決定的自動分類を返す。
pub open spec fn resolved_bucket_matches_manual_override_or_auto_rule(
    work_id: Option<&WorkIdBytes>,
    manual_buckets: Seq<ManualWorkBucket>,
    work_counts: Seq<WorkProductCount>,
    resolved: ResolvedWorkBucket,
) -> bool {
    let expected = match work_id {
        None => expected_resolved_work_bucket(None, manual_buckets, work_counts),
        Some(wid) => expected_resolved_work_bucket(Some(*wid), manual_buckets, work_counts),
    };
    resolved == expected
}

/// Note: 入力の確認対象商品列が `product_id` の厳密昇順（重複なし）である。
pub open spec fn products_are_sorted_and_unique_by_id(
    products: Seq<EvaluationCandidateProduct>,
) -> bool {
    forall|i: int, j: int|
        0 <= i < j < products.len() ==> (#[trigger] products[i]).product_id
            < (#[trigger] products[j]).product_id
}

/// Note: 評価レコード取得の `limit` が `1 <= limit <= 500` である。
pub open spec fn evaluation_limit_is_in_range(limit: usize) -> bool {
    1 <= limit <= MAX_EVALUATION_LIMIT
}

/// Whether a resolved bucket matches the requested bucket filter.
pub open spec fn bucket_matches_filter(
    resolved: ResolvedWorkBucket,
    filter: EvaluationBucketFilter,
) -> bool {
    match filter {
        EvaluationBucketFilter::Any => true,
        EvaluationBucketFilter::NoWork => resolved.bucket is None,
        EvaluationBucketFilter::Bucket(target) => resolved.bucket == Some(target),
    }
}

/// Whether a product is strictly past the cursor (or there is no cursor).
pub open spec fn product_is_after_cursor(product_id: u128, cursor: Option<u128>) -> bool {
    match cursor {
        None => true,
        Some(c) => product_id > c,
    }
}

/// Whether a single candidate product belongs to the filtered evaluation stream.
pub open spec fn product_is_eligible_for_evaluation(
    product: EvaluationCandidateProduct,
    manual_buckets: Seq<ManualWorkBucket>,
    work_counts: Seq<WorkProductCount>,
    query: EvaluationRecordsQuerySpec,
) -> bool {
    &&& product.status == ReviewStatus::Completed
    &&& product_is_after_cursor(product.product_id, query.cursor)
    &&& bucket_matches_filter(
        expected_resolved_work_bucket(product.work_id, manual_buckets, work_counts),
        query.bucket,
    )
}

/// All eligible products in `products[start..]` in original order with resolved buckets.
pub open spec fn eligible_evaluation_products_from(
    products: Seq<EvaluationCandidateProduct>,
    manual_buckets: Seq<ManualWorkBucket>,
    work_counts: Seq<WorkProductCount>,
    query: EvaluationRecordsQuerySpec,
    start: nat,
) -> Seq<EvaluationSelectedProduct>
    decreases products.len() - start,
{
    if start >= products.len() {
        Seq::empty()
    } else {
        let product = products[start as int];
        let rest = eligible_evaluation_products_from(
            products,
            manual_buckets,
            work_counts,
            query,
            start + 1,
        );
        if product_is_eligible_for_evaluation(product, manual_buckets, work_counts, query) {
            let entry = EvaluationSelectedProduct {
                product_id: product.product_id,
                work_id: product.work_id,
                resolved: expected_resolved_work_bucket(
                    product.work_id,
                    manual_buckets,
                    work_counts,
                ),
                source_index: start as usize,
            };
            seq![entry] + rest
        } else {
            rest
        }
    }
}

/// REVIEW-1: 確認完了商品の要求ページを解決済みバケット付きで重複なく返す。
pub open spec fn evaluation_page_contains_only_completed_matching_products_in_order(
    products: Seq<EvaluationCandidateProduct>,
    manual_buckets: Seq<ManualWorkBucket>,
    work_counts: Seq<WorkProductCount>,
    query: EvaluationRecordsQuerySpec,
    page: EvaluationRecordsPage,
) -> bool {
    let eligible = eligible_evaluation_products_from(
        products,
        manual_buckets,
        work_counts,
        query,
        0,
    );
    if eligible.len() <= query.limit {
        &&& page.items@ == eligible
        &&& page.next_cursor is None
    } else {
        &&& page.items@ == eligible.subrange(0, query.limit as int)
        &&& page.next_cursor == Some(eligible[query.limit as int - 1].product_id)
    }
}

/// Compares two `WorkIdBytes` values byte-for-byte.
fn work_id_eq(a: &WorkIdBytes, b: &WorkIdBytes) -> (same: bool)
    ensures
        same == (*a == *b),
{
    let mut i: usize = 0;
    while i < 16
        invariant
            0 <= i <= 16,
            forall|k: int| 0 <= k < i ==> a.bytes[k] == b.bytes[k],
        decreases 16 - i,
    {
        if a.bytes[i] != b.bytes[i] {
            return false;
        }
        i += 1;
    }
    proof {
        assert(a.bytes == b.bytes) by {
            assert(a.bytes@ =~= b.bytes@);
        };
    }
    true
}

/// Computes one FNV-1a 64-bit step in executable code.
fn fnv1a_64_step_exec(hash: u64, byte: u8) -> (next: u64)
    ensures
        next == fnv1a_64_step(hash, byte),
{
    let xored: u64 = hash ^ (byte as u64);
    let product: u128 = (xored as u128) * (FNV1A_64_PRIME as u128);
    let reduced: u128 = product % 0x1_0000_0000_0000_0000u128;
    reduced as u64
}

/// Computes the FNV-1a 64-bit hash of the 16 big-endian bytes of `work_id`.
fn fnv1a_64_work_id_exec(work_id: &WorkIdBytes) -> (hash: u64)
    ensures
        hash == fnv1a_64_work_id(*work_id),
{
    proof {
        reveal(fnv1a_64_work_id);
    }
    let h0 = fnv1a_64_step_exec(FNV1A_64_OFFSET_BASIS, work_id.bytes[0]);
    let h1 = fnv1a_64_step_exec(h0, work_id.bytes[1]);
    let h2 = fnv1a_64_step_exec(h1, work_id.bytes[2]);
    let h3 = fnv1a_64_step_exec(h2, work_id.bytes[3]);
    let h4 = fnv1a_64_step_exec(h3, work_id.bytes[4]);
    let h5 = fnv1a_64_step_exec(h4, work_id.bytes[5]);
    let h6 = fnv1a_64_step_exec(h5, work_id.bytes[6]);
    let h7 = fnv1a_64_step_exec(h6, work_id.bytes[7]);
    let h8 = fnv1a_64_step_exec(h7, work_id.bytes[8]);
    let h9 = fnv1a_64_step_exec(h8, work_id.bytes[9]);
    let h10 = fnv1a_64_step_exec(h9, work_id.bytes[10]);
    let h11 = fnv1a_64_step_exec(h10, work_id.bytes[11]);
    let h12 = fnv1a_64_step_exec(h11, work_id.bytes[12]);
    let h13 = fnv1a_64_step_exec(h12, work_id.bytes[13]);
    let h14 = fnv1a_64_step_exec(h13, work_id.bytes[14]);
    fnv1a_64_step_exec(h14, work_id.bytes[15])
}

/// Looks up the manual bucket override for `work_id`.
fn lookup_manual_bucket(
    work_id: &WorkIdBytes,
    manual_buckets: &Vec<ManualWorkBucket>,
) -> (found: Option<EvaluationBucket>)
    ensures
        found == find_manual_bucket(*work_id, manual_buckets@),
{
    let mut i: usize = 0;
    proof {
        assert(manual_buckets@.skip(0) =~= manual_buckets@);
    }
    while i < manual_buckets.len()
        invariant
            0 <= i <= manual_buckets.len(),
            find_manual_bucket(*work_id, manual_buckets@) == find_manual_bucket(
                *work_id,
                manual_buckets@.skip(i as int),
            ),
        decreases manual_buckets.len() - i,
    {
        proof {
            let tail = manual_buckets@.skip(i as int);
            assert(tail.len() > 0);
            assert(tail[0] == manual_buckets@[i as int]);
            assert(tail.skip(1) =~= manual_buckets@.skip((i + 1) as int));
        }
        if work_id_eq(&manual_buckets[i].work_id, work_id) {
            return Some(manual_buckets[i].bucket);
        }
        i += 1;
    }
    proof {
        assert(manual_buckets@.skip(manual_buckets.len() as int).len() == 0);
    }
    None
}

/// Looks up the total product count for `work_id` (0 if absent).
fn lookup_work_product_count(
    work_id: &WorkIdBytes,
    work_counts: &Vec<WorkProductCount>,
) -> (count: u64)
    ensures
        count == find_work_product_count(*work_id, work_counts@),
{
    let mut i: usize = 0;
    proof {
        assert(work_counts@.skip(0) =~= work_counts@);
    }
    while i < work_counts.len()
        invariant
            0 <= i <= work_counts.len(),
            find_work_product_count(*work_id, work_counts@) == find_work_product_count(
                *work_id,
                work_counts@.skip(i as int),
            ),
        decreases work_counts.len() - i,
    {
        proof {
            let tail = work_counts@.skip(i as int);
            assert(tail.len() > 0);
            assert(tail[0] == work_counts@[i as int]);
            assert(tail.skip(1) =~= work_counts@.skip((i + 1) as int));
        }
        if work_id_eq(&work_counts[i].work_id, work_id) {
            return work_counts[i].product_count;
        }
        i += 1;
    }
    proof {
        assert(work_counts@.skip(work_counts.len() as int).len() == 0);
    }
    0
}

/// Checks whether a resolved bucket matches the query filter.
fn check_bucket_matches_filter(
    resolved: ResolvedWorkBucket,
    filter: EvaluationBucketFilter,
) -> (matches: bool)
    ensures
        matches == bucket_matches_filter(resolved, filter),
{
    match filter {
        EvaluationBucketFilter::Any => true,
        EvaluationBucketFilter::NoWork => resolved.bucket.is_none(),
        EvaluationBucketFilter::Bucket(target) => match resolved.bucket {
            Some(actual) => matches!(
                (actual, target),
                (EvaluationBucket::Popular, EvaluationBucket::Popular)
                    | (EvaluationBucket::FewShot, EvaluationBucket::FewShot)
                    | (
                        EvaluationBucket::ExcludeFromTraining,
                        EvaluationBucket::ExcludeFromTraining,
                    )
            ),
            None => false,
        },
    }
}

/// Resolves the evaluation bucket for a work (manual override takes precedence over auto rule).
pub fn resolve_work_bucket(
    work_id: Option<&WorkIdBytes>,
    manual_buckets: &Vec<ManualWorkBucket>,
    work_counts: &Vec<WorkProductCount>,
) -> (resolved: ResolvedWorkBucket)
    requires
        // Note: 手動バケット指定および作品別商品数は work_id ごとに一意である。
        manual_buckets_are_unique_by_work_id(manual_buckets@),
        work_counts_are_unique_by_work_id(work_counts@),
    ensures
        // Note: work_id が None なら null、手動指定があれば manual、なければ FNV-1a と商品数(未収録時 0)の決定的自動分類を返す。
        resolved_bucket_matches_manual_override_or_auto_rule(
            work_id,
            manual_buckets@,
            work_counts@,
            resolved,
        ),
{
    match work_id {
        None => ResolvedWorkBucket {
            bucket: None,
            source: None,
        },
        Some(wid) => match lookup_manual_bucket(wid, manual_buckets) {
            Some(bucket) => ResolvedWorkBucket {
                bucket: Some(bucket),
                source: Some(BucketSource::Manual),
            },
            None => {
                let hash = fnv1a_64_work_id_exec(wid);
                let bucket = if hash % 100 < EXCLUDE_FROM_TRAINING_HASH_PERCENT {
                    EvaluationBucket::ExcludeFromTraining
                } else {
                    let count = lookup_work_product_count(wid, work_counts);
                    if count >= POPULAR_WORK_PRODUCT_THRESHOLD {
                        EvaluationBucket::Popular
                    } else {
                        EvaluationBucket::FewShot
                    }
                };
                ResolvedWorkBucket {
                    bucket: Some(bucket),
                    source: Some(BucketSource::Auto),
                }
            }
        },
    }
}

/// Selects one cursor-paginated page of completed evaluation records with resolved buckets.
pub fn select_evaluation_records_page(
    products: &Vec<EvaluationCandidateProduct>,
    manual_buckets: &Vec<ManualWorkBucket>,
    work_counts: &Vec<WorkProductCount>,
    query: &EvaluationRecordsQuerySpec,
) -> (page: EvaluationRecordsPage)
    requires
        // Note: 入力の product_id は昇順かつ重複がない。
        products_are_sorted_and_unique_by_id(products@),
        // Note: 手動バケット指定は work_id ごとに一意である。
        manual_buckets_are_unique_by_work_id(manual_buckets@),
        // Note: 作品別商品数は work_id ごとに一意である。
        work_counts_are_unique_by_work_id(work_counts@),
        // Note: limit は 1..=500 の範囲内である。
        evaluation_limit_is_in_range(query.limit),
    ensures
        // REVIEW-1: 確認完了商品の要求ページを解決済みバケット付きで重複なく返す。
        evaluation_page_contains_only_completed_matching_products_in_order(
            products@,
            manual_buckets@,
            work_counts@,
            *query,
            page,
        ),
{
    let mut items: Vec<EvaluationSelectedProduct> = Vec::new();
    let mut i: usize = 0;
    let ghost all_eligible = eligible_evaluation_products_from(
        products@,
        manual_buckets@,
        work_counts@,
        *query,
        0,
    );
    while i < products.len()
        invariant
            0 <= i <= products.len(),
            manual_buckets_are_unique_by_work_id(manual_buckets@),
            work_counts_are_unique_by_work_id(work_counts@),
            evaluation_limit_is_in_range(query.limit),
            items.len() <= query.limit,
            all_eligible == eligible_evaluation_products_from(
                products@,
                manual_buckets@,
                work_counts@,
                *query,
                0,
            ),
            all_eligible == items@ + eligible_evaluation_products_from(
                products@,
                manual_buckets@,
                work_counts@,
                *query,
                i as nat,
            ),
        decreases products.len() - i,
    {
        let product = products[i];
        let is_completed = match product.status {
            ReviewStatus::Completed => true,
            ReviewStatus::Pending => false,
        };
        let after_cursor = match query.cursor {
            None => true,
            Some(c) => product.product_id > c,
        };
        let work_ref = match &product.work_id {
            Some(w) => Some(w),
            None => None,
        };
        let resolved = resolve_work_bucket(work_ref, manual_buckets, work_counts);
        let matches_bucket = check_bucket_matches_filter(resolved, query.bucket);
        if is_completed && after_cursor && matches_bucket {
            let entry = EvaluationSelectedProduct {
                product_id: product.product_id,
                work_id: product.work_id,
                resolved,
                source_index: i,
            };
            if items.len() == query.limit {
                let last_id = items[items.len() - 1].product_id;
                proof {
                    let rest = eligible_evaluation_products_from(
                        products@,
                        manual_buckets@,
                        work_counts@,
                        *query,
                        (i + 1) as nat,
                    );
                    assert(all_eligible =~= items@ + (seq![entry] + rest));
                    assert(all_eligible.len() > query.limit);
                    assert(all_eligible.subrange(0, query.limit as int) =~= items@);
                    assert(all_eligible[query.limit as int - 1].product_id == last_id);
                }
                let page = EvaluationRecordsPage {
                    items,
                    next_cursor: Some(last_id),
                };
                proof {
                    assert(evaluation_page_contains_only_completed_matching_products_in_order(
                        products@,
                        manual_buckets@,
                        work_counts@,
                        *query,
                        page,
                    ));
                }
                return page;
            }
            proof {
                let rest = eligible_evaluation_products_from(
                    products@,
                    manual_buckets@,
                    work_counts@,
                    *query,
                    (i + 1) as nat,
                );
                assert(all_eligible =~= items@.push(entry) + rest);
            }
            items.push(entry);
        } else {
            proof {
                let rest = eligible_evaluation_products_from(
                    products@,
                    manual_buckets@,
                    work_counts@,
                    *query,
                    (i + 1) as nat,
                );
                assert(all_eligible =~= items@ + rest);
            }
        }
        i += 1;
    }
    proof {
        assert(eligible_evaluation_products_from(
            products@,
            manual_buckets@,
            work_counts@,
            *query,
            products.len() as nat,
        ) == Seq::<EvaluationSelectedProduct>::empty());
        assert(all_eligible =~= items@);
    }
    EvaluationRecordsPage {
        items,
        next_cursor: None,
    }
}

} // verus!

#[cfg(test)]
mod spots {
    use super::*;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    spec fn work_id_last(last: u8) -> WorkIdBytes {
        WorkIdBytes { bytes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, last] }
    }

    /// hash % 100 == 0 (< 20 -> ExcludeFromTraining)
    spec fn work_id_mod_0() -> WorkIdBytes {
        work_id_last(103)
    }

    /// hash % 100 == 19 (upper boundary of ExcludeFromTraining: 19 < 20)
    spec fn work_id_mod_19() -> WorkIdBytes {
        work_id_last(30)
    }

    /// hash % 100 == 20 (lower boundary outside ExcludeFromTraining: !(20 < 20))
    spec fn work_id_mod_20() -> WorkIdBytes {
        work_id_last(23)
    }

    /// hash % 100 == 99 (upper boundary of non-excluded mod 100)
    spec fn work_id_mod_99() -> WorkIdBytes {
        work_id_last(2)
    }

    proof fn lemma_fnv1a_test_vectors()
        ensures
            fnv1a_64_work_id(work_id_last(0)) == 0x8820_1fb9_60ff_6465u64,
            fnv1a_64_work_id(work_id_last(0)) % 100 == 21,
            fnv1a_64_work_id(work_id_last(1)) == 0x8820_1eb9_60ff_62b2u64,
            fnv1a_64_work_id(work_id_last(1)) % 100 == 10,
            fnv1a_64_work_id(work_id_mod_0()) == 0x8820_78b9_60ff_fba0u64,
            fnv1a_64_work_id(work_id_mod_0()) % 100 == 0,
            fnv1a_64_work_id(work_id_mod_19()) == 0x8820_31b9_60ff_82fbu64,
            fnv1a_64_work_id(work_id_mod_19()) % 100 == 19,
            fnv1a_64_work_id(work_id_mod_20()) == 0x8820_28b9_60ff_73b0u64,
            fnv1a_64_work_id(work_id_mod_20()) % 100 == 20,
            fnv1a_64_work_id(work_id_mod_99()) == 0x8820_1db9_60ff_60ffu64,
            fnv1a_64_work_id(work_id_mod_99()) % 100 == 99,
    {
        reveal(fnv1a_64_work_id);
        assert(fnv1a_64_work_id(work_id_last(0)) == 0x8820_1fb9_60ff_6465u64) by (compute_only);
        assert(fnv1a_64_work_id(work_id_last(1)) == 0x8820_1eb9_60ff_62b2u64) by (compute_only);
        assert(fnv1a_64_work_id(work_id_mod_0()) == 0x8820_78b9_60ff_fba0u64) by (compute_only);
        assert(fnv1a_64_work_id(work_id_mod_19()) == 0x8820_31b9_60ff_82fbu64) by (compute_only);
        assert(fnv1a_64_work_id(work_id_mod_20()) == 0x8820_28b9_60ff_73b0u64) by (compute_only);
        assert(fnv1a_64_work_id(work_id_mod_99()) == 0x8820_1db9_60ff_60ffu64) by (compute_only);
    }

    /// pdd_spot: review constants pin FNV-1a parameters, page limit, popular threshold, and hash percent.
    #[test]
    fn spot_constants_match_specification() {
        proof {
            assert(FNV1A_64_OFFSET_BASIS == 0xcbf2_9ce4_8422_2325u64);
            assert(FNV1A_64_PRIME == 0x0000_0100_0000_01b3u64);
            assert(MAX_EVALUATION_LIMIT == 500usize);
            assert(POPULAR_WORK_PRODUCT_THRESHOLD == 20u64);
            assert(EXCLUDE_FROM_TRAINING_HASH_PERCENT == 20u64);
        }
    }

    /// pdd_spot: FNV-1a 64-bit XORs each byte before multiplying mod 2^64 and hashes all 16 bytes in big-endian order.
    #[test]
    fn spot_fnv1a_64_step_and_work_id_byte_level() {
        proof {
            assert(fnv1a_64_step(FNV1A_64_OFFSET_BASIS, 0u8) == 0xaf63_bd4c_8601_b7dfu64)
                by (compute_only);
            assert(fnv1a_64_step(FNV1A_64_OFFSET_BASIS, 1u8) == 0xaf63_bc4c_8601_b62cu64)
                by (compute_only);
            assert(fnv1a_64_step(FNV1A_64_OFFSET_BASIS, 0xffu8) == 0xaf64_724c_8602_eb6eu64)
                by (compute_only);
            // FNV-1a differs from FNV-1 (multiply-then-XOR).
            assert(fnv1a_64_step(FNV1A_64_OFFSET_BASIS, 1u8) != 0xaf63_bd4c_8601_b7deu64)
                by (compute_only);

            reveal(fnv1a_64_work_id);
            assert(fnv1a_64_work_id(work_id_last(0)) == 0x8820_1fb9_60ff_6465u64) by (compute_only);
            assert(fnv1a_64_work_id(
                WorkIdBytes { bytes: [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
            ) == 0x3922_09f1_4dea_4c24u64) by (compute_only);
            assert(fnv1a_64_work_id(work_id_last(1)) == 0x8820_1eb9_60ff_62b2u64) by (compute_only);
            assert(fnv1a_64_work_id(
                WorkIdBytes { bytes: [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
            ) != fnv1a_64_work_id(work_id_last(1))) by (compute_only);
            assert(fnv1a_64_work_id(
                WorkIdBytes {
                    bytes: [
                        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98,
                        0x76, 0x54, 0x32, 0x10,
                    ],
                },
            ) == 0x933e_f53e_4fbd_ae75u64) by (compute_only);
            assert(fnv1a_64_work_id(
                WorkIdBytes {
                    bytes: [
                        0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe, 0xef, 0xcd, 0xab, 0x89,
                        0x67, 0x45, 0x23, 0x01,
                    ],
                },
            ) == 0xa01b_4884_41ed_8765u64) by (compute_only);
            assert(fnv1a_64_work_id(
                WorkIdBytes {
                    bytes: [
                        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98,
                        0x76, 0x54, 0x32, 0x10,
                    ],
                },
            ) != fnv1a_64_work_id(
                WorkIdBytes {
                    bytes: [
                        0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe, 0xef, 0xcd, 0xab, 0x89,
                        0x67, 0x45, 0x23, 0x01,
                    ],
                },
            )) by (compute_only);

            lemma_fnv1a_test_vectors();
        }
    }

    /// pdd_spot: auto_work_bucket excludes hash % 100 < 20 regardless of count, and splits >= 20 at count 19 vs 20.
    #[test]
    fn spot_auto_work_bucket_boundaries() {
        proof {
            proof_auto_work_bucket_boundaries();
        }
    }

    proof fn proof_auto_work_bucket_boundaries() {
        lemma_fnv1a_test_vectors();
        // hash % 100 == 0 and 19 -> ExcludeFromTraining even when product_count >= 20.
        assert(auto_work_bucket(work_id_mod_0(), 0) == EvaluationBucket::ExcludeFromTraining);
        assert(auto_work_bucket(work_id_mod_0(), 1000) == EvaluationBucket::ExcludeFromTraining);
        assert(auto_work_bucket(work_id_mod_19(), 0) == EvaluationBucket::ExcludeFromTraining);
        assert(auto_work_bucket(work_id_mod_19(), 19) == EvaluationBucket::ExcludeFromTraining);
        assert(auto_work_bucket(work_id_mod_19(), 20) == EvaluationBucket::ExcludeFromTraining);
        assert(auto_work_bucket(work_id_mod_19(), u64::MAX)
            == EvaluationBucket::ExcludeFromTraining);

        // hash % 100 == 20 and 99 -> FewShot for count <= 19, Popular for count >= 20.
        assert(auto_work_bucket(work_id_mod_20(), 0) == EvaluationBucket::FewShot);
        assert(auto_work_bucket(work_id_mod_20(), 19) == EvaluationBucket::FewShot);
        assert(auto_work_bucket(work_id_mod_20(), 20) == EvaluationBucket::Popular);
        assert(auto_work_bucket(work_id_mod_20(), 21) == EvaluationBucket::Popular);
        assert(auto_work_bucket(work_id_mod_20(), u64::MAX) == EvaluationBucket::Popular);

        assert(auto_work_bucket(work_id_mod_99(), 19) == EvaluationBucket::FewShot);
        assert(auto_work_bucket(work_id_mod_99(), 20) == EvaluationBucket::Popular);
    }

    /// pdd_spot: find_manual_bucket returns None when absent and Some when present; find_work_product_count defaults to 0.
    #[test]
    fn spot_lookup_helpers_manual_and_work_counts() {
        proof {
            let w1 = work_id_mod_19();
            let w2 = work_id_mod_20();
            let w3 = work_id_mod_99();
            assert(w1.bytes[15] != w2.bytes[15] && w1.bytes[15] != w3.bytes[15]
                && w2.bytes[15] != w3.bytes[15]);

            let empty_manual = Seq::<ManualWorkBucket>::empty();
            let manuals = seq![
                ManualWorkBucket { work_id: w1, bucket: EvaluationBucket::Popular },
                ManualWorkBucket { work_id: w2, bucket: EvaluationBucket::ExcludeFromTraining },
            ];
            reveal_with_fuel(find_manual_bucket, 4);
            assert(find_manual_bucket(w1, empty_manual) is None);
            assert(find_manual_bucket(w1, manuals) == Some(EvaluationBucket::Popular));
            assert(manuals.skip(1)[0] == manuals[1]);
            assert(find_manual_bucket(w2, manuals) == Some(EvaluationBucket::ExcludeFromTraining));
            assert(find_manual_bucket(w3, manuals) is None);

            let empty_counts = Seq::<WorkProductCount>::empty();
            let counts = seq![
                WorkProductCount { work_id: w1, product_count: 5 },
                WorkProductCount { work_id: w2, product_count: 20 },
            ];
            reveal_with_fuel(find_work_product_count, 4);
            assert(find_work_product_count(w1, empty_counts) == 0);
            assert(find_work_product_count(w1, counts) == 5);
            assert(counts.skip(1)[0] == counts[1]);
            assert(find_work_product_count(w2, counts) == 20);
            assert(find_work_product_count(w3, counts) == 0);
        }
    }

    /// pdd_spot: None work_id resolves to None/None; manual overrides beat auto rules; absent count defaults to 0.
    #[test]
    fn spot_resolved_work_bucket_none_manual_and_auto() {
        proof {
            proof_resolved_work_bucket_none_manual_and_auto();
        }
    }

    proof fn proof_resolved_work_bucket_none_manual_and_auto() {
        lemma_fnv1a_test_vectors();
        let w_excl = work_id_mod_19();
        let w_pop = work_id_mod_20();
        let w_few = work_id_mod_99();
        let w_absent = work_id_last(1);
        let w_absent_non_excl = work_id_last(0);

        assert(w_excl.bytes[15] != w_pop.bytes[15] && w_excl.bytes[15] != w_few.bytes[15]
            && w_excl.bytes[15] != w_absent.bytes[15]
            && w_excl.bytes[15] != w_absent_non_excl.bytes[15]
            && w_pop.bytes[15] != w_few.bytes[15]
            && w_pop.bytes[15] != w_absent.bytes[15]
            && w_pop.bytes[15] != w_absent_non_excl.bytes[15]
            && w_few.bytes[15] != w_absent.bytes[15]
            && w_few.bytes[15] != w_absent_non_excl.bytes[15]);

        reveal_with_fuel(find_manual_bucket, 5);
        reveal_with_fuel(find_work_product_count, 5);

        let manuals = seq![
            ManualWorkBucket { work_id: w_excl, bucket: EvaluationBucket::Popular },
            ManualWorkBucket { work_id: w_pop, bucket: EvaluationBucket::FewShot },
        ];
        let counts = seq![
            WorkProductCount { work_id: w_excl, product_count: 50 },
            WorkProductCount { work_id: w_pop, product_count: 20 },
            WorkProductCount { work_id: w_few, product_count: 19 },
        ];

        // None work_id always resolves to None/None even with non-empty manuals/counts.
        let none_expected = ResolvedWorkBucket { bucket: None, source: None };
        assert(expected_resolved_work_bucket(None, manuals, counts) == none_expected);
        assert(resolved_bucket_matches_manual_override_or_auto_rule(
            None,
            manuals,
            counts,
            none_expected,
        ));
        assert(!resolved_bucket_matches_manual_override_or_auto_rule(
            None,
            manuals,
            counts,
            ResolvedWorkBucket {
                bucket: Some(EvaluationBucket::FewShot),
                source: Some(BucketSource::Auto),
            },
        ));

        // Manual override beats auto ExcludeFromTraining (hash % 100 == 19).
        let manual_pop = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::Popular),
            source: Some(BucketSource::Manual),
        };
        assert(expected_resolved_work_bucket(Some(w_excl), manuals, counts) == manual_pop);
        assert(resolved_bucket_matches_manual_override_or_auto_rule(
            Some(&w_excl),
            manuals,
            counts,
            manual_pop,
        ));
        // Same bucket with wrong source (Auto instead of Manual) is rejected.
        assert(!resolved_bucket_matches_manual_override_or_auto_rule(
            Some(&w_excl),
            manuals,
            counts,
            ResolvedWorkBucket {
                bucket: Some(EvaluationBucket::Popular),
                source: Some(BucketSource::Auto),
            },
        ));

        // Manual override beats auto Popular (hash % 100 == 20, count == 20).
        assert(manuals.skip(1)[0] == manuals[1]);
        let manual_few = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::FewShot),
            source: Some(BucketSource::Manual),
        };
        assert(expected_resolved_work_bucket(Some(w_pop), manuals, counts) == manual_few);
        assert(resolved_bucket_matches_manual_override_or_auto_rule(
            Some(&w_pop),
            manuals,
            counts,
            manual_few,
        ));

        // Without manual override: count == 19 -> Auto FewShot; count == 20 -> Auto Popular; absent -> count 0 -> Auto FewShot.
        assert(counts.skip(1).skip(1)[0] == counts[2]);
        let auto_few = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::FewShot),
            source: Some(BucketSource::Auto),
        };
        assert(expected_resolved_work_bucket(Some(w_few), manuals, counts) == auto_few);
        assert(expected_resolved_work_bucket(Some(w_absent_non_excl), manuals, counts)
            == auto_few);

        let empty_manuals = Seq::<ManualWorkBucket>::empty();
        let auto_pop = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::Popular),
            source: Some(BucketSource::Auto),
        };
        let auto_excl = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::ExcludeFromTraining),
            source: Some(BucketSource::Auto),
        };
        assert(counts.skip(1)[0] == counts[1]);
        assert(expected_resolved_work_bucket(Some(w_pop), empty_manuals, counts) == auto_pop);
        assert(expected_resolved_work_bucket(Some(w_excl), empty_manuals, counts) == auto_excl);
        assert(resolved_bucket_matches_manual_override_or_auto_rule(
            Some(&w_pop),
            empty_manuals,
            counts,
            auto_pop,
        ));
        assert(!resolved_bucket_matches_manual_override_or_auto_rule(
            Some(&w_pop),
            empty_manuals,
            counts,
            ResolvedWorkBucket {
                bucket: Some(EvaluationBucket::Popular),
                source: Some(BucketSource::Manual),
            },
        ));
        assert(expected_resolved_work_bucket(Some(w_absent), empty_manuals, counts)
            == auto_excl);
    }

    /// pdd_spot: uniqueness, strict ascending product_id ordering, and limit range [1, 500] preconditions.
    #[test]
    fn spot_preconditions_uniqueness_sorting_and_limit() {
        proof {
            let w1 = work_id_last(1);
            let w2 = work_id_last(2);
            let w3 = work_id_last(3);

            // manual_buckets_are_unique_by_work_id
            assert(manual_buckets_are_unique_by_work_id(Seq::<ManualWorkBucket>::empty()));
            assert(manual_buckets_are_unique_by_work_id(seq![
                ManualWorkBucket { work_id: w1, bucket: EvaluationBucket::Popular },
            ]));
            assert(manual_buckets_are_unique_by_work_id(seq![
                ManualWorkBucket { work_id: w1, bucket: EvaluationBucket::Popular },
                ManualWorkBucket { work_id: w2, bucket: EvaluationBucket::FewShot },
            ]));
            let dup_manual = seq![
                ManualWorkBucket { work_id: w1, bucket: EvaluationBucket::Popular },
                ManualWorkBucket { work_id: w2, bucket: EvaluationBucket::FewShot },
                ManualWorkBucket { work_id: w1, bucket: EvaluationBucket::ExcludeFromTraining },
            ];
            assert(!manual_buckets_are_unique_by_work_id(dup_manual)) by {
                assert(dup_manual[0].work_id == dup_manual[2].work_id);
            }

            // work_counts_are_unique_by_work_id
            assert(work_counts_are_unique_by_work_id(Seq::<WorkProductCount>::empty()));
            assert(work_counts_are_unique_by_work_id(seq![
                WorkProductCount { work_id: w1, product_count: 10 },
                WorkProductCount { work_id: w2, product_count: 20 },
                WorkProductCount { work_id: w3, product_count: 30 },
            ]));
            let dup_counts = seq![
                WorkProductCount { work_id: w1, product_count: 10 },
                WorkProductCount { work_id: w1, product_count: 20 },
            ];
            assert(!work_counts_are_unique_by_work_id(dup_counts)) by {
                assert(dup_counts[0].work_id == dup_counts[1].work_id);
            }

            // products_are_sorted_and_unique_by_id
            let p10 = EvaluationCandidateProduct {
                product_id: 10,
                work_id: None,
                status: ReviewStatus::Completed,
            };
            let p20 = EvaluationCandidateProduct {
                product_id: 20,
                work_id: None,
                status: ReviewStatus::Completed,
            };
            let p30 = EvaluationCandidateProduct {
                product_id: 30,
                work_id: None,
                status: ReviewStatus::Pending,
            };
            assert(products_are_sorted_and_unique_by_id(Seq::<EvaluationCandidateProduct>::empty()));
            assert(products_are_sorted_and_unique_by_id(seq![p10]));
            assert(products_are_sorted_and_unique_by_id(seq![p10, p20, p30]));
            let dup_prod = seq![p10, p10];
            assert(!products_are_sorted_and_unique_by_id(dup_prod)) by {
                assert(dup_prod[0].product_id == dup_prod[1].product_id);
            }
            let unsorted_prod = seq![p10, p30, p20];
            assert(!products_are_sorted_and_unique_by_id(unsorted_prod)) by {
                assert(unsorted_prod[1].product_id > unsorted_prod[2].product_id);
            }

            // evaluation_limit_is_in_range: 0/1/500/501
            assert(!evaluation_limit_is_in_range(0));
            assert(evaluation_limit_is_in_range(1));
            assert(evaluation_limit_is_in_range(500));
            assert(!evaluation_limit_is_in_range(501));
            assert(!evaluation_limit_is_in_range(usize::MAX));
        }
    }

    /// pdd_spot: bucket filter matching, strict cursor comparison (> vs ==), and product eligibility.
    #[test]
    fn spot_bucket_filter_cursor_and_eligibility() {
        proof {
            proof_bucket_filter_cursor_and_eligibility();
        }
    }

    proof fn proof_bucket_filter_cursor_and_eligibility() {
        lemma_fnv1a_test_vectors();
        let r_none = ResolvedWorkBucket { bucket: None, source: None };
        let r_pop_auto = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::Popular),
            source: Some(BucketSource::Auto),
        };
        let r_pop_manual = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::Popular),
            source: Some(BucketSource::Manual),
        };
        let r_few = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::FewShot),
            source: Some(BucketSource::Auto),
        };
        let r_excl = ResolvedWorkBucket {
            bucket: Some(EvaluationBucket::ExcludeFromTraining),
            source: Some(BucketSource::Auto),
        };

        // Any matches everything.
        assert(bucket_matches_filter(r_none, EvaluationBucketFilter::Any));
        assert(bucket_matches_filter(r_pop_auto, EvaluationBucketFilter::Any));
        assert(bucket_matches_filter(r_few, EvaluationBucketFilter::Any));
        assert(bucket_matches_filter(r_excl, EvaluationBucketFilter::Any));

        // NoWork matches only None.
        assert(bucket_matches_filter(r_none, EvaluationBucketFilter::NoWork));
        assert(!bucket_matches_filter(r_pop_auto, EvaluationBucketFilter::NoWork));
        assert(!bucket_matches_filter(r_few, EvaluationBucketFilter::NoWork));
        assert(!bucket_matches_filter(r_excl, EvaluationBucketFilter::NoWork));

        // Bucket(target) matches target regardless of Auto/Manual and rejects others and None.
        assert(bucket_matches_filter(
            r_pop_auto,
            EvaluationBucketFilter::Bucket(EvaluationBucket::Popular),
        ));
        assert(bucket_matches_filter(
            r_pop_manual,
            EvaluationBucketFilter::Bucket(EvaluationBucket::Popular),
        ));
        assert(!bucket_matches_filter(
            r_none,
            EvaluationBucketFilter::Bucket(EvaluationBucket::Popular),
        ));
        assert(!bucket_matches_filter(
            r_few,
            EvaluationBucketFilter::Bucket(EvaluationBucket::Popular),
        ));
        assert(bucket_matches_filter(
            r_few,
            EvaluationBucketFilter::Bucket(EvaluationBucket::FewShot),
        ));
        assert(bucket_matches_filter(
            r_excl,
            EvaluationBucketFilter::Bucket(EvaluationBucket::ExcludeFromTraining),
        ));

        // Cursor is strictly greater: == is rejected, > is accepted.
        assert(product_is_after_cursor(0, None));
        assert(product_is_after_cursor(u128::MAX, None));
        assert(!product_is_after_cursor(99, Some(100)));
        assert(!product_is_after_cursor(100, Some(100)));
        assert(product_is_after_cursor(101, Some(100)));

        // Eligibility combines Completed, cursor, and bucket filter.
        let manuals = Seq::<ManualWorkBucket>::empty();
        let counts = seq![WorkProductCount { work_id: work_id_mod_20(), product_count: 20 }];
        let q = EvaluationRecordsQuerySpec {
            cursor: Some(100),
            limit: 10,
            bucket: EvaluationBucketFilter::Bucket(EvaluationBucket::Popular),
        };
        let ok = EvaluationCandidateProduct {
            product_id: 101,
            work_id: Some(work_id_mod_20()),
            status: ReviewStatus::Completed,
        };
        let pending = EvaluationCandidateProduct { status: ReviewStatus::Pending, ..ok };
        let at_cursor = EvaluationCandidateProduct { product_id: 100, ..ok };
        let wrong_bucket = EvaluationCandidateProduct { work_id: None, ..ok };
        assert(product_is_eligible_for_evaluation(ok, manuals, counts, q));
        assert(!product_is_eligible_for_evaluation(pending, manuals, counts, q));
        assert(!product_is_eligible_for_evaluation(at_cursor, manuals, counts, q));
        assert(!product_is_eligible_for_evaluation(wrong_bucket, manuals, counts, q));
    }

    /// pdd_spot: page selection filters Pending, cursor <= c, and bucket filters while preserving original source_index and order.
    #[test]
    fn spot_page_selection_filters_and_source_index() {
        proof {
            proof_page_selection_filters_and_source_index();
        }
    }

    proof fn proof_page_selection_filters_and_source_index() {
        lemma_fnv1a_test_vectors();
        let w_excl_overridden = work_id_mod_19();
        let w_pop_auto = work_id_mod_20();
        let w_few_absent = work_id_mod_99();
        let w_excl_auto = work_id_mod_0();
        assert(w_excl_overridden.bytes[15] != w_pop_auto.bytes[15]
            && w_excl_overridden.bytes[15] != w_few_absent.bytes[15]
            && w_excl_overridden.bytes[15] != w_excl_auto.bytes[15]
            && w_pop_auto.bytes[15] != w_few_absent.bytes[15]
            && w_pop_auto.bytes[15] != w_excl_auto.bytes[15]
            && w_few_absent.bytes[15] != w_excl_auto.bytes[15]);
        reveal_with_fuel(find_manual_bucket, 4);
        reveal_with_fuel(find_work_product_count, 4);

        let manuals = seq![
            ManualWorkBucket { work_id: w_excl_overridden, bucket: EvaluationBucket::Popular },
        ];
        let counts = seq![
            WorkProductCount { work_id: w_pop_auto, product_count: 20 },
        ];

        let products = seq![
            EvaluationCandidateProduct {
                product_id: 10,
                work_id: Some(w_pop_auto),
                status: ReviewStatus::Pending,
            },
            EvaluationCandidateProduct {
                product_id: 20,
                work_id: None,
                status: ReviewStatus::Completed,
            },
            EvaluationCandidateProduct {
                product_id: 30,
                work_id: Some(w_excl_overridden),
                status: ReviewStatus::Completed,
            },
            EvaluationCandidateProduct {
                product_id: 40,
                work_id: Some(w_few_absent),
                status: ReviewStatus::Completed,
            },
            EvaluationCandidateProduct {
                product_id: 50,
                work_id: Some(w_excl_auto),
                status: ReviewStatus::Completed,
            },
        ];

        let e1_nowork = EvaluationSelectedProduct {
            product_id: 20,
            work_id: None,
            resolved: ResolvedWorkBucket { bucket: None, source: None },
            source_index: 1,
        };
        let e2_manual_pop = EvaluationSelectedProduct {
            product_id: 30,
            work_id: Some(w_excl_overridden),
            resolved: ResolvedWorkBucket {
                bucket: Some(EvaluationBucket::Popular),
                source: Some(BucketSource::Manual),
            },
            source_index: 2,
        };
        let e3_auto_few = EvaluationSelectedProduct {
            product_id: 40,
            work_id: Some(w_few_absent),
            resolved: ResolvedWorkBucket {
                bucket: Some(EvaluationBucket::FewShot),
                source: Some(BucketSource::Auto),
            },
            source_index: 3,
        };
        let e4_auto_excl = EvaluationSelectedProduct {
            product_id: 50,
            work_id: Some(w_excl_auto),
            resolved: ResolvedWorkBucket {
                bucket: Some(EvaluationBucket::ExcludeFromTraining),
                source: Some(BucketSource::Auto),
            },
            source_index: 4,
        };

        // Empty input yields empty page with next_cursor == None.
        let q_any = EvaluationRecordsQuerySpec {
            cursor: None,
            limit: 10,
            bucket: EvaluationBucketFilter::Any,
        };
        assert(eligible_evaluation_products_from(
            Seq::<EvaluationCandidateProduct>::empty(),
            manuals,
            counts,
            q_any,
            0,
        ) =~= Seq::<EvaluationSelectedProduct>::empty());

        // Any filter skips Pending (index 0) and keeps indices 1, 2, 3, 4 in order.
        assert(eligible_evaluation_products_from(products, manuals, counts, q_any, 0)
            =~= seq![e1_nowork, e2_manual_pop, e3_auto_few, e4_auto_excl]) by {
            reveal_with_fuel(eligible_evaluation_products_from, 6);
        }

        // Cursor == 20 excludes product_id 20 (index 1), keeps indices 2, 3, 4 with original source_index.
        let q_after_20 = EvaluationRecordsQuerySpec { cursor: Some(20), ..q_any };
        assert(eligible_evaluation_products_from(products, manuals, counts, q_after_20, 0)
            =~= seq![e2_manual_pop, e3_auto_few, e4_auto_excl]) by {
            reveal_with_fuel(eligible_evaluation_products_from, 6);
        }

        // NoWork filter selects only index 1.
        let q_nowork = EvaluationRecordsQuerySpec {
            cursor: None,
            limit: 10,
            bucket: EvaluationBucketFilter::NoWork,
        };
        assert(eligible_evaluation_products_from(products, manuals, counts, q_nowork, 0)
            =~= seq![e1_nowork]) by {
            reveal_with_fuel(eligible_evaluation_products_from, 6);
        }

        // Bucket(Popular) selects manual-overridden index 2 (not Pending index 0).
        let q_pop = EvaluationRecordsQuerySpec {
            cursor: None,
            limit: 10,
            bucket: EvaluationBucketFilter::Bucket(EvaluationBucket::Popular),
        };
        assert(eligible_evaluation_products_from(products, manuals, counts, q_pop, 0)
            =~= seq![e2_manual_pop]) by {
            reveal_with_fuel(eligible_evaluation_products_from, 6);
        }

        // Bucket(FewShot) selects index 3 (absent from work_counts -> count 0 -> FewShot).
        let q_few = EvaluationRecordsQuerySpec {
            cursor: None,
            limit: 10,
            bucket: EvaluationBucketFilter::Bucket(EvaluationBucket::FewShot),
        };
        assert(eligible_evaluation_products_from(products, manuals, counts, q_few, 0)
            =~= seq![e3_auto_few]) by {
            reveal_with_fuel(eligible_evaluation_products_from, 6);
        }

        // Bucket(ExcludeFromTraining) selects index 4, NOT index 2 (manual override took precedence).
        let q_excl = EvaluationRecordsQuerySpec {
            cursor: None,
            limit: 10,
            bucket: EvaluationBucketFilter::Bucket(EvaluationBucket::ExcludeFromTraining),
        };
        assert(eligible_evaluation_products_from(products, manuals, counts, q_excl, 0)
            =~= seq![e4_auto_excl]) by {
            reveal_with_fuel(eligible_evaluation_products_from, 6);
        }
    }

    /// pdd_spot: exact limit yields next_cursor = None; overflow yields first limit items and next_cursor = Some(last_returned_id).
    #[test]
    fn spot_page_selection_exact_limit_vs_overflow_and_next_cursor() {
        proof {
            let manuals = Seq::<ManualWorkBucket>::empty();
            let counts = Seq::<WorkProductCount>::empty();
            let products = seq![
                EvaluationCandidateProduct {
                    product_id: 10,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
                EvaluationCandidateProduct {
                    product_id: 20,
                    work_id: None,
                    status: ReviewStatus::Pending,
                },
                EvaluationCandidateProduct {
                    product_id: 30,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
                EvaluationCandidateProduct {
                    product_id: 40,
                    work_id: None,
                    status: ReviewStatus::Pending,
                },
                EvaluationCandidateProduct {
                    product_id: 50,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
            ];
            let e0 = EvaluationSelectedProduct {
                product_id: 10,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 0,
            };
            let e2 = EvaluationSelectedProduct {
                product_id: 30,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 2,
            };
            let e4 = EvaluationSelectedProduct {
                product_id: 50,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 4,
            };

            let q_under = EvaluationRecordsQuerySpec {
                cursor: None,
                limit: 4,
                bucket: EvaluationBucketFilter::Any,
            };
            let q_exact = EvaluationRecordsQuerySpec { limit: 3, ..q_under };
            let q_over_2 = EvaluationRecordsQuerySpec { limit: 2, ..q_under };
            let q_over_1 = EvaluationRecordsQuerySpec { limit: 1, ..q_under };
            let q_page_2 = EvaluationRecordsQuerySpec { cursor: Some(30), limit: 2, ..q_under };

            assert(eligible_evaluation_products_from(products, manuals, counts, q_under, 0)
                =~= seq![e0, e2, e4]) by {
                reveal_with_fuel(eligible_evaluation_products_from, 6);
            }
            assert(eligible_evaluation_products_from(products, manuals, counts, q_exact, 0)
                =~= seq![e0, e2, e4]) by {
                reveal_with_fuel(eligible_evaluation_products_from, 6);
            }
            assert(eligible_evaluation_products_from(products, manuals, counts, q_over_2, 0)
                =~= seq![e0, e2, e4]) by {
                reveal_with_fuel(eligible_evaluation_products_from, 6);
            }
            assert(eligible_evaluation_products_from(products, manuals, counts, q_over_1, 0)
                =~= seq![e0, e2, e4]) by {
                reveal_with_fuel(eligible_evaluation_products_from, 6);
            }
            assert(eligible_evaluation_products_from(products, manuals, counts, q_page_2, 0)
                =~= seq![e4]) by {
                reveal_with_fuel(eligible_evaluation_products_from, 6);
            }

            // Under limit (3 < 4): all 3 items, next_cursor == None.
            assert forall|page: EvaluationRecordsPage|
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    manuals,
                    counts,
                    q_under,
                    page,
                ) <==> (page.items@ == seq![e0, e2, e4] && page.next_cursor is None) by {}

            // Exact limit (3 == 3): all 3 items, next_cursor == None (not Some(50)!).
            assert forall|page: EvaluationRecordsPage|
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    manuals,
                    counts,
                    q_exact,
                    page,
                ) <==> (page.items@ == seq![e0, e2, e4] && page.next_cursor is None) by {}

            // Overflow (3 > 2): first 2 items in order, next_cursor == Some(30).
            assert forall|page: EvaluationRecordsPage|
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    manuals,
                    counts,
                    q_over_2,
                    page,
                ) <==> (page.items@ == seq![e0, e2] && page.next_cursor == Some(30u128)) by {
                assert(seq![e0, e2, e4].subrange(0, 2) =~= seq![e0, e2]);
            }

            // Minimum limit 1 with overflow (3 > 1): first item only, next_cursor == Some(10).
            assert forall|page: EvaluationRecordsPage|
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    manuals,
                    counts,
                    q_over_1,
                    page,
                ) <==> (page.items@ == seq![e0] && page.next_cursor == Some(10u128)) by {
                assert(seq![e0, e2, e4].subrange(0, 1) =~= seq![e0]);
            }

            // Follow-up page using next_cursor = Some(30): remaining item e4, next_cursor == None.
            assert forall|page: EvaluationRecordsPage|
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    manuals,
                    counts,
                    q_page_2,
                    page,
                ) <==> (page.items@ == seq![e4] && page.next_cursor is None) by {}
        }
    }

    /// pdd_refute: hash % 100 == 20 is not ExcludeFromTraining.
    #[cfg(pdd_refute = "review_hash_percent_20_not_excluded")]
    #[test]
    fn refute_hash_percent_20_not_excluded() {
        proof {
            lemma_fnv1a_test_vectors();
            assert(auto_work_bucket(work_id_mod_20(), 0) == EvaluationBucket::ExcludeFromTraining);
        }
    }

    /// pdd_refute: product_count == 19 is not Popular.
    #[cfg(pdd_refute = "review_count_19_not_popular")]
    #[test]
    fn refute_count_19_not_popular() {
        proof {
            lemma_fnv1a_test_vectors();
            assert(auto_work_bucket(work_id_mod_20(), 19) == EvaluationBucket::Popular);
        }
    }

    /// pdd_refute: manual override takes precedence over auto ExcludeFromTraining.
    #[cfg(pdd_refute = "review_manual_override_beats_auto")]
    #[test]
    fn refute_manual_override_beats_auto() {
        proof {
            lemma_fnv1a_test_vectors();
            let w = work_id_mod_19();
            let manuals = seq![
                ManualWorkBucket { work_id: w, bucket: EvaluationBucket::Popular },
            ];
            let counts = Seq::<WorkProductCount>::empty();
            assert(resolved_bucket_matches_manual_override_or_auto_rule(
                Some(&w),
                manuals,
                counts,
                ResolvedWorkBucket {
                    bucket: Some(EvaluationBucket::ExcludeFromTraining),
                    source: Some(BucketSource::Auto),
                },
            ));
        }
    }

    /// pdd_refute: None work_id cannot resolve to an automatic bucket.
    #[cfg(pdd_refute = "review_none_work_id_has_no_bucket")]
    #[test]
    fn refute_none_work_id_has_no_bucket() {
        proof {
            assert(resolved_bucket_matches_manual_override_or_auto_rule(
                None,
                Seq::<ManualWorkBucket>::empty(),
                Seq::<WorkProductCount>::empty(),
                ResolvedWorkBucket {
                    bucket: Some(EvaluationBucket::FewShot),
                    source: Some(BucketSource::Auto),
                },
            ));
        }
    }

    /// pdd_refute: limit == 0 is rejected by evaluation_limit_is_in_range.
    #[cfg(pdd_refute = "review_limit_zero_rejected")]
    #[test]
    fn refute_limit_zero_rejected() {
        proof {
            assert(evaluation_limit_is_in_range(0));
        }
    }

    /// pdd_refute: limit == 501 is rejected by evaluation_limit_is_in_range.
    #[cfg(pdd_refute = "review_limit_501_rejected")]
    #[test]
    fn refute_limit_501_rejected() {
        proof {
            assert(evaluation_limit_is_in_range(501));
        }
    }

    /// pdd_refute: a Pending product cannot be selected into an evaluation page.
    #[cfg(pdd_refute = "review_pending_product_not_selected")]
    #[test]
    fn refute_pending_product_not_selected() {
        proof {
            let e0 = EvaluationSelectedProduct {
                product_id: 10,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 0,
            };
            let products = seq![
                EvaluationCandidateProduct {
                    product_id: 10,
                    work_id: None,
                    status: ReviewStatus::Pending,
                },
            ];
            let q = EvaluationRecordsQuerySpec {
                cursor: None,
                limit: 10,
                bucket: EvaluationBucketFilter::Any,
            };
            assert forall|page: EvaluationRecordsPage|
                page.items@ == seq![e0] && page.next_cursor is None implies
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    Seq::<ManualWorkBucket>::empty(),
                    Seq::<WorkProductCount>::empty(),
                    q,
                    page,
                ) by {}
        }
    }

    /// pdd_refute: a product with product_id == cursor is not after the cursor.
    #[cfg(pdd_refute = "review_cursor_equal_not_selected")]
    #[test]
    fn refute_cursor_equal_not_selected() {
        proof {
            assert(product_is_after_cursor(42, Some(42)));
        }
    }

    /// pdd_refute: when eligible count equals limit exactly, next_cursor cannot be Some.
    #[cfg(pdd_refute = "review_exact_limit_has_no_next_cursor")]
    #[test]
    fn refute_exact_limit_has_no_next_cursor() {
        proof {
            let e0 = EvaluationSelectedProduct {
                product_id: 10,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 0,
            };
            let products = seq![
                EvaluationCandidateProduct {
                    product_id: 10,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
            ];
            let q = EvaluationRecordsQuerySpec {
                cursor: None,
                limit: 1,
                bucket: EvaluationBucketFilter::Any,
            };
            assert forall|page: EvaluationRecordsPage|
                page.items@ == seq![e0] && page.next_cursor == Some(10u128) implies
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    Seq::<ManualWorkBucket>::empty(),
                    Seq::<WorkProductCount>::empty(),
                    q,
                    page,
                ) by {}
        }
    }

    /// pdd_refute: when more eligible items exist than limit, next_cursor cannot be None.
    #[cfg(pdd_refute = "review_overflow_requires_next_cursor")]
    #[test]
    fn refute_overflow_requires_next_cursor() {
        proof {
            let e0 = EvaluationSelectedProduct {
                product_id: 10,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 0,
            };
            let products = seq![
                EvaluationCandidateProduct {
                    product_id: 10,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
                EvaluationCandidateProduct {
                    product_id: 20,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
            ];
            let q = EvaluationRecordsQuerySpec {
                cursor: None,
                limit: 1,
                bucket: EvaluationBucketFilter::Any,
            };
            assert forall|page: EvaluationRecordsPage|
                page.items@ == seq![e0] && page.next_cursor is None implies
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    Seq::<ManualWorkBucket>::empty(),
                    Seq::<WorkProductCount>::empty(),
                    q,
                    page,
                ) by {}
        }
    }

    /// pdd_refute: source_index must point to the item's original index in products, not its output index.
    #[cfg(pdd_refute = "review_wrong_source_index_rejected")]
    #[test]
    fn refute_wrong_source_index_rejected() {
        proof {
            let e0 = EvaluationSelectedProduct {
                product_id: 20,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 0,
            };
            let products = seq![
                EvaluationCandidateProduct {
                    product_id: 10,
                    work_id: None,
                    status: ReviewStatus::Pending,
                },
                EvaluationCandidateProduct {
                    product_id: 20,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
            ];
            let q = EvaluationRecordsQuerySpec {
                cursor: None,
                limit: 10,
                bucket: EvaluationBucketFilter::Any,
            };
            assert forall|page: EvaluationRecordsPage|
                page.items@ == seq![e0] && page.next_cursor is None implies
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    Seq::<ManualWorkBucket>::empty(),
                    Seq::<WorkProductCount>::empty(),
                    q,
                    page,
                ) by {}
        }
    }

    /// pdd_refute: returned page items must preserve ascending product order.
    #[cfg(pdd_refute = "review_out_of_order_page_rejected")]
    #[test]
    fn refute_out_of_order_page_rejected() {
        proof {
            let e1 = EvaluationSelectedProduct {
                product_id: 20,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 1,
            };
            let e0 = EvaluationSelectedProduct {
                product_id: 10,
                work_id: None,
                resolved: ResolvedWorkBucket { bucket: None, source: None },
                source_index: 0,
            };
            let products = seq![
                EvaluationCandidateProduct {
                    product_id: 10,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
                EvaluationCandidateProduct {
                    product_id: 20,
                    work_id: None,
                    status: ReviewStatus::Completed,
                },
            ];
            let q = EvaluationRecordsQuerySpec {
                cursor: None,
                limit: 10,
                bucket: EvaluationBucketFilter::Any,
            };
            assert forall|page: EvaluationRecordsPage|
                page.items@ == seq![e1, e0] && page.next_cursor is None implies
                #[trigger] evaluation_page_contains_only_completed_matching_products_in_order(
                    products,
                    Seq::<ManualWorkBucket>::empty(),
                    Seq::<WorkProductCount>::empty(),
                    q,
                    page,
                ) by {}
        }
    }

    } // verus!
}
