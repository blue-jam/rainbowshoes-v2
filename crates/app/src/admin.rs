//! Admin review API authentication entrypoint and evaluation dataset handlers (plans/m3-review.md).

// The planned signatures take `&Vec`, as the rest of the verified code does.
#![allow(clippy::ptr_arg)]

use axum::extract::{RawQuery, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::Response;
#[allow(unused_imports)]
use rainbowshoes_domain::review::{
    EvaluationCandidateProduct, EvaluationRecordsPage, EvaluationRecordsQuerySpec,
    ManualWorkBucket, WorkProductCount, select_evaluation_records_page,
};
#[cfg(verus_only)]
use rainbowshoes_domain::review::{
    evaluation_limit_is_in_range,
    evaluation_page_contains_only_completed_matching_products_in_order,
    manual_buckets_are_unique_by_work_id, products_are_sorted_and_unique_by_id,
    work_counts_are_unique_by_work_id,
};
use vstd::prelude::*;

#[allow(unused_imports)]
use crate::admin_api::{
    self, EvaluationProductMetadata, EvaluationRecordsResponse, ProblemDetails,
};
use crate::db::Db;

verus! {

/// Verified Basic authentication credentials held by `/api/v1/admin` middleware.
// TRUSTED: opaque credentials container; constant-time comparison lives in the auth adapter.
#[verifier::external_body]
#[verifier::external_derive]
#[derive(Clone)]
pub struct AdminBasicAuth {
    user: String,
    password: String,
}

/// Application state for `/api/v1/admin` handlers.
// TRUSTED: opaque application state carrying the DB pool and admin credentials.
#[verifier::external_body]
#[verifier::external_derive]
#[derive(Clone)]
pub struct AdminAppState {
    pub db: Db,
    pub auth: AdminBasicAuth,
}

/// Opaque per-product metadata loaded alongside the verified evaluation snapshot.
// TRUSTED: opaque metadata carried from the REPEATABLE READ READ ONLY snapshot to JSON serialization.
#[verifier::external_body]
pub struct EvaluationSnapshotDetails {
    metadata: Vec<EvaluationProductMetadata>,
}

/// Evaluation snapshot loaded in a single `REPEATABLE READ READ ONLY` transaction.
pub struct EvaluationSnapshot {
    pub products: Vec<EvaluationCandidateProduct>,
    pub manual_buckets: Vec<ManualWorkBucket>,
    pub work_counts: Vec<WorkProductCount>,
    pub details: EvaluationSnapshotDetails,
}

/// Abstract predicate: the request carries an `Authorization` header whose Basic credentials
/// (ASCII case-insensitive `Basic` scheme, `split_once(':')`) match `auth`.
pub uninterp spec fn basic_credentials_match(req: Request, auth: AdminBasicAuth) -> bool;

/// Abstract predicate: the response was produced by forwarding the request through
/// `forward_authenticated_admin_request`.
pub uninterp spec fn response_was_forwarded(response: Response) -> bool;

/// Abstract predicate: the response is `401 Unauthorized` with `WWW-Authenticate: Basic realm="admin"`
/// and RFC 9457 `application/problem+json` body.
pub uninterp spec fn response_is_401_unauthorized_with_basic_challenge(response: Response) -> bool;

/// BASIC-1: 資格情報が一致しない要求は確認用データを読み書きせず401を返す。
pub open spec fn unauthorized_request_returns_401_without_forwarding(
    req: Request,
    auth: AdminBasicAuth,
    response: Response,
) -> bool {
    !basic_credentials_match(req, auth) ==> (
        response_is_401_unauthorized_with_basic_challenge(response)
        && !response_was_forwarded(response)
    )
}

/// BASIC-1-FWD: 資格情報が一致する要求は確認用ハンドラーへ転送する。
pub open spec fn authorized_request_is_forwarded(
    req: Request,
    auth: AdminBasicAuth,
    response: Response,
) -> bool {
    basic_credentials_match(req, auth) ==> response_was_forwarded(response)
}

/// View of an optional raw query string as a sequence of characters.
pub open spec fn raw_query_view(raw: Option<String>) -> Option<Seq<char>> {
    match raw {
        None => None,
        Some(s) => Some(s@),
    }
}

/// Abstract parser spec for `GET /api/v1/admin/evaluation/records` query parameters.
pub uninterp spec fn parsed_evaluation_query(
    raw: Option<Seq<char>>,
) -> Option<EvaluationRecordsQuerySpec>;

/// Abstract snapshot loaded from `state` during a single `REPEATABLE READ READ ONLY` transaction.
pub uninterp spec fn evaluation_snapshot_of(state: AdminAppState) -> Option<EvaluationSnapshot>;

/// Abstract predicate: the response is `400 Bad Request` (`application/problem+json`).
pub uninterp spec fn response_is_400_bad_request(response: Response) -> bool;

/// Abstract predicate: the response is `500 Internal Server Error` (`application/problem+json`).
pub uninterp spec fn response_is_500_internal_error(response: Response) -> bool;

/// Abstract predicate: the response is `200 OK` serializing `page` against `snapshot`.
pub uninterp spec fn response_is_200_evaluation_page(
    snapshot: EvaluationSnapshot,
    page: EvaluationRecordsPage,
    response: Response,
) -> bool;

/// REVIEW-1: クエリ不正は 400、DB 失敗は 500、成功時は state のスナップショットに対する REVIEW-1 適合 200 応答のみ返す。
pub open spec fn evaluation_handler_returns_400_500_or_verified_200_page(
    state: AdminAppState,
    raw_query: Option<String>,
    response: Response,
) -> bool {
    match parsed_evaluation_query(raw_query_view(raw_query)) {
        None => response_is_400_bad_request(response),
        Some(query) => match evaluation_snapshot_of(state) {
            None => response_is_500_internal_error(response),
            Some(snap) => exists|page: EvaluationRecordsPage|
                evaluation_limit_is_in_range(query.limit)
                && evaluation_page_contains_only_completed_matching_products_in_order(
                    snap.products@,
                    snap.manual_buckets@,
                    snap.work_counts@,
                    query,
                    page,
                )
                && #[trigger] response_is_200_evaluation_page(snap, page, response),
        },
    }
}

/// Snapshot satisfies the preconditions of `select_evaluation_records_page`.
pub open spec fn snapshot_is_well_formed(snapshot: EvaluationSnapshot) -> bool {
    products_are_sorted_and_unique_by_id(snapshot.products@)
        && manual_buckets_are_unique_by_work_id(snapshot.manual_buckets@)
        && work_counts_are_unique_by_work_id(snapshot.work_counts@)
}

/// Result of checking Basic credentials equals the abstract predicate `basic_credentials_match`.
pub open spec fn basic_credentials_match_result(
    req: Request,
    auth: AdminBasicAuth,
    matched: bool,
) -> bool {
    matched == basic_credentials_match(req, auth)
}

/// Response is `401 Unauthorized` with Basic challenge and was never forwarded to any handler.
pub open spec fn response_is_401_without_forwarding(response: Response) -> bool {
    response_is_401_unauthorized_with_basic_challenge(response) && !response_was_forwarded(response)
}

/// Parsed query matches `parsed_evaluation_query` and enforces `1 <= limit <= 500`.
pub open spec fn parsed_evaluation_query_result(
    raw: Option<String>,
    parsed: Option<EvaluationRecordsQuerySpec>,
) -> bool {
    parsed == parsed_evaluation_query(raw_query_view(raw))
        && match parsed {
            None => true,
            Some(q) => evaluation_limit_is_in_range(q.limit),
        }
}

/// Loaded evaluation snapshot matches `evaluation_snapshot_of(state)` and is well-formed on success.
pub open spec fn loaded_evaluation_snapshot_matches_state(
    state: AdminAppState,
    snapshot: Option<EvaluationSnapshot>,
) -> bool {
    snapshot == evaluation_snapshot_of(state)
        && match snapshot {
            None => true,
            Some(snap) => snapshot_is_well_formed(snap),
        }
}

/// Checks whether the request's `Authorization` header matches `auth` in constant time.
// TRUSTED: parses RFC 9110/7617 Basic header (ASCII case-insensitive scheme, split_once(':')) and compares in constant time.
#[verifier::external_body]
fn check_basic_credentials(req: &Request, auth: &AdminBasicAuth) -> (matched: bool)
    ensures
        // Note: 資格情報照合の結果は spec 述語 basic_credentials_match と一致する。
        basic_credentials_match_result(*req, *auth, matched),
{
    admin_api::verify_basic_auth_header(req, &auth.user, &auth.password)
}

/// Builds a `401 Unauthorized` response with `WWW-Authenticate: Basic realm="admin"` and RFC 9457 body,
/// logging the failed attempt without credentials.
// TRUSTED: returns 401 with WWW-Authenticate and application/problem+json without calling Next or touching DB.
#[verifier::external_body]
fn unauthorized_admin_response(req: &Request) -> (response: Response)
    ensures
        // Note: 応答は未転送の 401 Basic チャレンジ応答である。
        response_is_401_without_forwarding(response),
{
    admin_api::unauthorized_problem_response(req)
}

/// Forwards an authenticated admin request to the inner router.
// TRUSTED: invokes axum::middleware::Next::run(req) once and returns its Response unmodified.
#[verifier::external_body]
async fn forward_authenticated_admin_request(
    next: Next,
    req: Request,
    auth: &AdminBasicAuth,
) -> (response: Response)
    requires
        // Note: Basic 資格情報が一致した要求だけを後続ハンドラーへ転送できる。
        basic_credentials_match(req, *auth),
    ensures
        // Note: 応答は後続ハンドラーへ転送した結果である。
        response_was_forwarded(response),
{
    let _ = auth;
    next.run(req).await
}

/// Basic authentication middleware mounted at the outer edge of `/api/v1/admin`.
pub async fn require_admin_basic_auth(
    auth: State<AdminBasicAuth>,
    req: Request,
    next: Next,
) -> (response: Response)
    ensures
        // BASIC-1: 資格情報が一致しない要求は確認用データを読み書きせず401を返す。
        unauthorized_request_returns_401_without_forwarding(req, auth.0, response),
        // BASIC-1-FWD: 資格情報が一致する要求は確認用ハンドラーへ転送する。
        authorized_request_is_forwarded(req, auth.0, response),
{
    if check_basic_credentials(&req, &auth.0) {
        forward_authenticated_admin_request(next, req, &auth.0).await
    } else {
        unauthorized_admin_response(&req)
    }
}

/// Parses and validates query parameters for `GET /api/v1/admin/evaluation/records`.
// TRUSTED: strictly parses cursor/limit(1..=500)/bucket without allowing unknown, duplicate, or empty params.
#[verifier::external_body]
fn parse_evaluation_records_query(
    raw: &Option<String>,
) -> (parsed: Option<EvaluationRecordsQuerySpec>)
    ensures
        // Note: クエリ解析結果と limit 範囲 1..=500 を保証する。
        parsed_evaluation_query_result(*raw, parsed),
{
    admin_api::parse_evaluation_records_query_runtime(raw.as_deref()).ok()
}

/// Builds a `400 Bad Request` (`application/problem+json`) response for an invalid evaluation query.
// TRUSTED: returns RFC 9457 400 response describing the invalid evaluation query parameter.
#[verifier::external_body]
fn bad_request_evaluation_response(raw: &Option<String>) -> (response: Response)
    ensures
        // Note: 不正クエリに対する 400 Bad Request 応答を返す。
        response_is_400_bad_request(response),
{
    let detail = admin_api::parse_evaluation_records_query_runtime(raw.as_deref())
        .err()
        .unwrap_or_else(|| "Invalid query parameter".to_owned());
    admin_api::problem_response(
        StatusCode::BAD_REQUEST,
        detail,
        "/api/v1/admin/evaluation/records",
    )
}

/// Loads the evaluation snapshot in a single `REPEATABLE READ READ ONLY` transaction.
// TRUSTED: reads products ordered by id ASC (unique), unique manual_buckets, unique work_counts,
// and judged candidate IDs in one REPEATABLE READ READ ONLY PostgreSQL transaction.
#[verifier::external_body]
async fn load_evaluation_snapshot(state: &AdminAppState) -> (snapshot: Option<EvaluationSnapshot>)
    ensures
        // Note: DB 読込結果は state のスナップショットと一致し、成功時は整形式である。
        loaded_evaluation_snapshot_matches_state(*state, snapshot),
{
    match admin_api::load_evaluation_snapshot_runtime(state).await {
        Ok((products, manual_buckets, work_counts, metadata)) => Some(EvaluationSnapshot {
            products,
            manual_buckets,
            work_counts,
            details: EvaluationSnapshotDetails { metadata },
        }),
        Err(error) => {
            tracing::error!(%error, "Failed to load evaluation records snapshot");
            None
        }
    }
}

/// Builds a `500 Internal Server Error` (`application/problem+json`) response when DB load fails.
// TRUSTED: returns RFC 9457 500 response on database snapshot failure.
#[verifier::external_body]
fn internal_error_evaluation_response() -> (response: Response)
    ensures
        // Note: DB 読込失敗時の 500 Internal Server Error 応答を返す。
        response_is_500_internal_error(response),
{
    admin_api::problem_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to load evaluation records",
        "/api/v1/admin/evaluation/records",
    )
}

/// Serializes the verified evaluation records page against the loaded snapshot into `200 OK`.
// TRUSTED: serializes only the verified page items and next_cursor into application/json 200 OK.
#[verifier::external_body]
fn build_evaluation_records_200_response(
    snapshot: &EvaluationSnapshot,
    page: &EvaluationRecordsPage,
) -> (response: Response)
    ensures
        // Note: 検証済みページを 200 OK JSON 応答へ変換する。
        response_is_200_evaluation_page(*snapshot, *page, response),
{
    admin_api::build_evaluation_records_200_runtime(&snapshot.details.metadata, page)
}

/// `GET /api/v1/admin/evaluation/records` handler verified against REVIEW-1.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    get,
    path = "/evaluation/records",
    params(
        ("cursor" = Option<String>, Query, description = "Last product_id UUID from previous page"),
        ("limit" = Option<usize>, Query, description = "Page size (1..=500, default 100)"),
        ("bucket" = Option<String>, Query, description = "popular, few_shot, exclude_from_training, or no_work")
    ),
    responses(
        (status = OK, description = "Evaluation records page", body = EvaluationRecordsResponse),
        (status = BAD_REQUEST, description = "Invalid query parameter", body = ProblemDetails),
        (status = UNAUTHORIZED, description = "Basic authentication required", body = ProblemDetails),
        (status = INTERNAL_SERVER_ERROR, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn get_evaluation_records(
    state: State<AdminAppState>,
    query: RawQuery,
) -> (response: Response)
    ensures
        // Note: REVIEW-1 — クエリ不正は 400、DB 失敗は 500、成功時は state.0 のスナップショットに対する REVIEW-1 適合 200 応答のみ返す。
        evaluation_handler_returns_400_500_or_verified_200_page(state.0, query.0, response),
{
    let parsed = match parse_evaluation_records_query(&query.0) {
        Some(q) => q,
        None => return bad_request_evaluation_response(&query.0),
    };
    let snapshot = match load_evaluation_snapshot(&state.0).await {
        Some(snap) => snap,
        None => return internal_error_evaluation_response(),
    };
    let page = select_evaluation_records_page(
        &snapshot.products,
        &snapshot.manual_buckets,
        &snapshot.work_counts,
        &parsed,
    );
    build_evaluation_records_200_response(&snapshot, &page)
}

} // verus!

impl AdminBasicAuth {
    /// Creates validated Basic authentication credentials.
    pub fn new(user: String, password: String) -> Self {
        Self { user, password }
    }

    /// Returns the authenticated username (recorded in `completed_by` and `updated_by`).
    pub fn user(&self) -> &str {
        &self.user
    }
}

#[cfg(test)]
mod spots {
    use super::*;
    #[cfg(verus_only)]
    use rainbowshoes_domain::review::eligible_evaluation_products_from;
    #[allow(unused_imports)]
    use rainbowshoes_domain::review::{
        EvaluationBucket, EvaluationBucketFilter, EvaluationSelectedProduct, ResolvedWorkBucket,
        ReviewStatus, WorkIdBytes,
    };
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// pdd_spot: unauthorized requests must return 401 with Basic challenge and must never be forwarded.
    #[test]
    fn spot_unauthorized_request_returns_401_without_forwarding() {
        proof {
            // Unauthorized + 401 + not forwarded => holds.
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                !basic_credentials_match(req, auth)
                    && response_is_401_unauthorized_with_basic_challenge(resp)
                    && !response_was_forwarded(resp) implies
                #[trigger] unauthorized_request_returns_401_without_forwarding(req, auth, resp) by {}

            // Unauthorized + not 401 => fails even when not forwarded.
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                !basic_credentials_match(req, auth)
                    && !response_is_401_unauthorized_with_basic_challenge(resp)
                    && !response_was_forwarded(resp) implies
                !#[trigger] unauthorized_request_returns_401_without_forwarding(req, auth, resp) by {}

            // Unauthorized + forwarded => fails even when 401 challenge is set.
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                !basic_credentials_match(req, auth)
                    && response_is_401_unauthorized_with_basic_challenge(resp)
                    && response_was_forwarded(resp) implies
                !#[trigger] unauthorized_request_returns_401_without_forwarding(req, auth, resp) by {}

            // Authorized => vacuously holds regardless of response properties.
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                basic_credentials_match(req, auth) implies
                #[trigger] unauthorized_request_returns_401_without_forwarding(req, auth, resp) by {}
        }
    }

    /// pdd_spot: authorized requests must be forwarded; combined with BASIC-1, auth strictly partitions 401 vs forward.
    #[test]
    fn spot_authorized_request_is_forwarded() {
        proof {
            // Authorized + forwarded => holds.
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                basic_credentials_match(req, auth) && response_was_forwarded(resp) implies
                #[trigger] authorized_request_is_forwarded(req, auth, resp) by {}

            // Authorized + not forwarded => fails even when 401 challenge is set.
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                basic_credentials_match(req, auth)
                    && !response_was_forwarded(resp)
                    && response_is_401_unauthorized_with_basic_challenge(resp) implies
                !#[trigger] authorized_request_is_forwarded(req, auth, resp) by {}

            // Unauthorized => vacuously holds.
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                !basic_credentials_match(req, auth) implies
                #[trigger] authorized_request_is_forwarded(req, auth, resp) by {}

            // Conjunction of BASIC-1 and BASIC-1-FWD enforces exact forwarding iff credentials match.
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                unauthorized_request_returns_401_without_forwarding(req, auth, resp)
                    && #[trigger] authorized_request_is_forwarded(req, auth, resp) implies (
                response_was_forwarded(resp) <==> basic_credentials_match(req, auth)
            ) by {}
        }
    }

    /// pdd_spot: raw_query_view maps None to None and Some(s) to Some(s@), keeping Some("") distinct from None.
    #[test]
    fn spot_raw_query_view() {
        proof {
            assert(raw_query_view(None) is None);
            assert forall|s: String| #[trigger] raw_query_view(Some(s)) == Some(s@) by {}
            assert forall|s: String| s@.len() == 0 implies (
                #[trigger] raw_query_view(Some(s)) == Some(Seq::<char>::empty())
                    && raw_query_view(Some(s)) != raw_query_view(None)
            ) by {
                assert(s@ =~= Seq::<char>::empty());
            }
        }
    }

    /// pdd_spot: invalid query requires 400 (taking precedence over DB failure); valid query + DB failure requires 500.
    #[test]
    fn spot_evaluation_handler_400_and_500_branches() {
        proof {
            // Invalid query -> holds iff 400, even when snapshot loading also fails.
            assert forall|state: AdminAppState, raw: Option<String>, resp: Response|
                parsed_evaluation_query(raw_query_view(raw)) is None implies (
                #[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
                    <==> response_is_400_bad_request(resp)
            ) by {}

            // Invalid query + DB None + 500 (not 400) -> rejected (400 takes precedence over 500).
            assert forall|state: AdminAppState, raw: Option<String>, resp: Response|
                parsed_evaluation_query(raw_query_view(raw)) is None
                    && evaluation_snapshot_of(state) is None
                    && response_is_500_internal_error(resp)
                    && !response_is_400_bad_request(resp) implies
                !#[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
                by {}

            // Valid query + DB None -> holds iff 500.
            assert forall|state: AdminAppState, raw: Option<String>, resp: Response|
                parsed_evaluation_query(raw_query_view(raw)) is Some
                    && evaluation_snapshot_of(state) is None implies (
                #[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
                    <==> response_is_500_internal_error(resp)
            ) by {}

            // Valid query + DB None + 400 (not 500) -> rejected.
            assert forall|state: AdminAppState, raw: Option<String>, resp: Response|
                parsed_evaluation_query(raw_query_view(raw)) is Some
                    && evaluation_snapshot_of(state) is None
                    && response_is_400_bad_request(resp)
                    && !response_is_500_internal_error(resp) implies
                !#[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
                by {}
        }
    }

    /// pdd_spot: valid query + loaded snapshot requires in-range limit, REVIEW-1-compliant page, and 200 tied to that snapshot.
    #[test]
    fn spot_evaluation_handler_200_branch() {
        proof {
            proof_evaluation_handler_200_branch_abstract();
            proof_evaluation_handler_200_branch_concrete();
        }
    }

    proof fn proof_evaluation_handler_200_branch_abstract() {
        // Positive case: valid query with in-range limit, loaded snapshot, matching page, and 200 response.
        assert forall|
            state: AdminAppState,
            raw: Option<String>,
            page: EvaluationRecordsPage,
            resp: Response,
        |
            parsed_evaluation_query(raw_query_view(raw)) is Some
                && evaluation_snapshot_of(state) is Some
                && evaluation_limit_is_in_range(
                    parsed_evaluation_query(raw_query_view(raw))->0.limit,
                )
                && evaluation_page_contains_only_completed_matching_products_in_order(
                    evaluation_snapshot_of(state)->0.products@,
                    evaluation_snapshot_of(state)->0.manual_buckets@,
                    evaluation_snapshot_of(state)->0.work_counts@,
                    parsed_evaluation_query(raw_query_view(raw))->0,
                    page,
                )
                && #[trigger] response_is_200_evaluation_page(
                    evaluation_snapshot_of(state)->0,
                    page,
                    resp,
                ) implies
            #[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
            by {}

        // Out-of-range limit (0 or 501) fails even if 200 response exists for a matching page.
        assert forall|
            state: AdminAppState,
            raw: Option<String>,
            resp: Response,
        |
            parsed_evaluation_query(raw_query_view(raw)) is Some
                && evaluation_snapshot_of(state) is Some
                && (parsed_evaluation_query(raw_query_view(raw))->0.limit == 0
                    || parsed_evaluation_query(raw_query_view(raw))->0.limit == 501) implies
            !#[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
            by {}

        // Response tied only to a different snapshot (not state's snapshot) is rejected.
        assert forall|
            state: AdminAppState,
            raw: Option<String>,
            resp: Response,
        |
            parsed_evaluation_query(raw_query_view(raw)) is Some
                && evaluation_snapshot_of(state) is Some
                && (forall|p: EvaluationRecordsPage|
                    !#[trigger] response_is_200_evaluation_page(
                        evaluation_snapshot_of(state)->0,
                        p,
                        resp,
                    )) implies
            !#[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
            by {}
    }

    proof fn proof_evaluation_handler_200_branch_concrete() {
        let c_done = EvaluationCandidateProduct {
            product_id: 10,
            work_id: None,
            status: ReviewStatus::Completed,
        };
        let c_pend = EvaluationCandidateProduct {
            product_id: 20,
            work_id: None,
            status: ReviewStatus::Pending,
        };
        let selected = EvaluationSelectedProduct {
            product_id: 10,
            work_id: None,
            resolved: ResolvedWorkBucket { bucket: None, source: None },
            source_index: 0,
        };
        let q_ok = EvaluationRecordsQuerySpec {
            cursor: None,
            limit: 10,
            bucket: EvaluationBucketFilter::Any,
        };

        // Concrete snapshot positive case: 1 Completed + 1 Pending product with limit 10.
        assert forall|
            state: AdminAppState,
            raw: Option<String>,
            page: EvaluationRecordsPage,
            resp: Response,
        |
            parsed_evaluation_query(raw_query_view(raw)) == Some(q_ok)
                && evaluation_snapshot_of(state) is Some
                && evaluation_snapshot_of(state)->0.products@ == seq![c_done, c_pend]
                && evaluation_snapshot_of(state)->0.manual_buckets@
                    == Seq::<ManualWorkBucket>::empty()
                && evaluation_snapshot_of(state)->0.work_counts@
                    == Seq::<WorkProductCount>::empty()
                && page.items@ == seq![selected]
                && page.next_cursor is None
                && #[trigger] response_is_200_evaluation_page(
                    evaluation_snapshot_of(state)->0,
                    page,
                    resp,
                ) implies
            #[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
            by {
            let snap = evaluation_snapshot_of(state)->0;
            assert(eligible_evaluation_products_from(
                snap.products@,
                snap.manual_buckets@,
                snap.work_counts@,
                q_ok,
                0,
            ) =~= seq![selected]) by {
                reveal_with_fuel(eligible_evaluation_products_from, 4);
            }
            assert(evaluation_limit_is_in_range(q_ok.limit));
            assert(evaluation_page_contains_only_completed_matching_products_in_order(
                snap.products@,
                snap.manual_buckets@,
                snap.work_counts@,
                q_ok,
                page,
            ));
        }

        // 200 response whose serialized page violates REVIEW-1 (e.g., non-empty page when snapshot has only Pending) is rejected.
        assert forall|
            state: AdminAppState,
            raw: Option<String>,
            resp: Response,
        |
            parsed_evaluation_query(raw_query_view(raw)) == Some(q_ok)
                && evaluation_snapshot_of(state) is Some
                && evaluation_snapshot_of(state)->0.products@ == seq![c_pend]
                && evaluation_snapshot_of(state)->0.manual_buckets@
                    == Seq::<ManualWorkBucket>::empty()
                && evaluation_snapshot_of(state)->0.work_counts@
                    == Seq::<WorkProductCount>::empty()
                && (forall|p: EvaluationRecordsPage|
                    #[trigger] response_is_200_evaluation_page(
                        evaluation_snapshot_of(state)->0,
                        p,
                        resp,
                    ) ==> p.items@.len() > 0) implies
            !#[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
            by {
            let snap = evaluation_snapshot_of(state)->0;
            assert(eligible_evaluation_products_from(
                snap.products@,
                snap.manual_buckets@,
                snap.work_counts@,
                q_ok,
                0,
            ) =~= Seq::<EvaluationSelectedProduct>::empty()) by {
                reveal_with_fuel(eligible_evaluation_products_from, 3);
            }
            if evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp) {
                let p = choose|p: EvaluationRecordsPage|
                    evaluation_limit_is_in_range(q_ok.limit)
                        && evaluation_page_contains_only_completed_matching_products_in_order(
                            snap.products@,
                            snap.manual_buckets@,
                            snap.work_counts@,
                            q_ok,
                            p,
                        )
                        && #[trigger] response_is_200_evaluation_page(snap, p, resp);
                assert(p.items@.len() == 0);
                assert(p.items@.len() > 0);
            }
        }
    }

    /// pdd_spot: snapshot_is_well_formed holds iff products are strictly sorted/unique and manual_buckets & work_counts have unique work_ids.
    #[test]
    fn spot_snapshot_is_well_formed() {
        proof {
            let w1 = WorkIdBytes { bytes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] };
            let w2 = WorkIdBytes { bytes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2] };
            let p1 = EvaluationCandidateProduct {
                product_id: 1,
                work_id: Some(w1),
                status: ReviewStatus::Completed,
            };
            let p2 = EvaluationCandidateProduct {
                product_id: 2,
                work_id: Some(w2),
                status: ReviewStatus::Pending,
            };
            let m1 = ManualWorkBucket { work_id: w1, bucket: EvaluationBucket::Popular };
            let m2 = ManualWorkBucket { work_id: w2, bucket: EvaluationBucket::FewShot };
            let c1 = WorkProductCount { work_id: w1, product_count: 10 };
            let c2 = WorkProductCount { work_id: w2, product_count: 25 };

            // Empty snapshot is well-formed.
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == Seq::<EvaluationCandidateProduct>::empty()
                    && snap.manual_buckets@ == Seq::<ManualWorkBucket>::empty()
                    && snap.work_counts@ == Seq::<WorkProductCount>::empty() implies
                #[trigger] snapshot_is_well_formed(snap) by {}

            // Non-empty valid snapshot is well-formed.
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == seq![p1, p2]
                    && snap.manual_buckets@ == seq![m1, m2]
                    && snap.work_counts@ == seq![c1, c2] implies
                #[trigger] snapshot_is_well_formed(snap) by {}

            // Unsorted products fails even when manual_buckets and work_counts are valid.
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == seq![p2, p1]
                    && snap.manual_buckets@ == seq![m1, m2]
                    && snap.work_counts@ == seq![c1, c2] implies
                !#[trigger] snapshot_is_well_formed(snap) by {
                assert(snap.products@[0].product_id > snap.products@[1].product_id);
            }

            // Duplicate product_id fails.
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == seq![p1, p1]
                    && snap.manual_buckets@ == seq![m1, m2]
                    && snap.work_counts@ == seq![c1, c2] implies
                !#[trigger] snapshot_is_well_formed(snap) by {
                assert(snap.products@[0].product_id == snap.products@[1].product_id);
            }

            // Duplicate manual_buckets work_id fails even when products and work_counts are valid.
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == seq![p1, p2]
                    && snap.manual_buckets@ == seq![m1, m1]
                    && snap.work_counts@ == seq![c1, c2] implies
                !#[trigger] snapshot_is_well_formed(snap) by {
                assert(snap.manual_buckets@[0].work_id == snap.manual_buckets@[1].work_id);
            }

            // Duplicate work_counts work_id fails even when products and manual_buckets are valid.
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == seq![p1, p2]
                    && snap.manual_buckets@ == seq![m1, m2]
                    && snap.work_counts@ == seq![c1, c1] implies
                !#[trigger] snapshot_is_well_formed(snap) by {
                assert(snap.work_counts@[0].work_id == snap.work_counts@[1].work_id);
            }
        }
    }

    /// pdd_refute: an unauthorized request cannot be forwarded even if it returns 401.
    #[cfg(pdd_refute = "admin_unauth_forwarded_rejected")]
    #[test]
    fn refute_unauth_forwarded_rejected() {
        proof {
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                !basic_credentials_match(req, auth)
                    && response_is_401_unauthorized_with_basic_challenge(resp)
                    && response_was_forwarded(resp) implies
                #[trigger] unauthorized_request_returns_401_without_forwarding(req, auth, resp) by {}
        }
    }

    /// pdd_refute: an unauthorized request cannot return a non-401 response.
    #[cfg(pdd_refute = "admin_unauth_non_401_rejected")]
    #[test]
    fn refute_unauth_non_401_rejected() {
        proof {
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                !basic_credentials_match(req, auth)
                    && !response_is_401_unauthorized_with_basic_challenge(resp)
                    && !response_was_forwarded(resp) implies
                #[trigger] unauthorized_request_returns_401_without_forwarding(req, auth, resp) by {}
        }
    }

    /// pdd_refute: an authorized request cannot be rejected without forwarding.
    #[cfg(pdd_refute = "admin_auth_not_forwarded_rejected")]
    #[test]
    fn refute_auth_not_forwarded_rejected() {
        proof {
            assert forall|req: Request, auth: AdminBasicAuth, resp: Response|
                basic_credentials_match(req, auth)
                    && !response_was_forwarded(resp) implies
                #[trigger] authorized_request_is_forwarded(req, auth, resp) by {}
        }
    }

    /// pdd_refute: an invalid query cannot return 500 instead of 400.
    #[cfg(pdd_refute = "admin_invalid_query_non_400_rejected")]
    #[test]
    fn refute_invalid_query_non_400_rejected() {
        proof {
            assert forall|state: AdminAppState, raw: Option<String>, resp: Response|
                parsed_evaluation_query(raw_query_view(raw)) is None
                    && evaluation_snapshot_of(state) is None
                    && response_is_500_internal_error(resp)
                    && !response_is_400_bad_request(resp) implies
                #[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
                by {}
        }
    }

    /// pdd_refute: a DB snapshot failure on a valid query cannot return 400 instead of 500.
    #[cfg(pdd_refute = "admin_db_error_non_500_rejected")]
    #[test]
    fn refute_db_error_non_500_rejected() {
        proof {
            assert forall|state: AdminAppState, raw: Option<String>, resp: Response|
                parsed_evaluation_query(raw_query_view(raw)) is Some
                    && evaluation_snapshot_of(state) is None
                    && response_is_400_bad_request(resp)
                    && !response_is_500_internal_error(resp) implies
                #[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
                by {}
        }
    }

    /// pdd_refute: a 200 response with out-of-range limit (0) cannot satisfy the handler spec.
    #[cfg(pdd_refute = "admin_out_of_range_limit_200_rejected")]
    #[test]
    fn refute_out_of_range_limit_200_rejected() {
        proof {
            assert forall|
                state: AdminAppState,
                raw: Option<String>,
                page: EvaluationRecordsPage,
                resp: Response,
            |
                parsed_evaluation_query(raw_query_view(raw)) is Some
                    && evaluation_snapshot_of(state) is Some
                    && parsed_evaluation_query(raw_query_view(raw))->0.limit == 0
                    && evaluation_snapshot_of(state)->0.products@
                        == Seq::<EvaluationCandidateProduct>::empty()
                    && page.items@ == Seq::<EvaluationSelectedProduct>::empty()
                    && page.next_cursor is None
                    && #[trigger] response_is_200_evaluation_page(
                        evaluation_snapshot_of(state)->0,
                        page,
                        resp,
                    ) implies
                #[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
                by {}
        }
    }

    /// pdd_refute: a 200 response serializing a page with a Pending product cannot satisfy the handler spec.
    #[cfg(pdd_refute = "admin_invalid_page_200_rejected")]
    #[test]
    fn refute_invalid_page_200_rejected() {
        proof {
            let c_pend = EvaluationCandidateProduct {
                product_id: 20,
                work_id: None,
                status: ReviewStatus::Pending,
            };
            let q_ok = EvaluationRecordsQuerySpec {
                cursor: None,
                limit: 10,
                bucket: EvaluationBucketFilter::Any,
            };
            assert forall|
                state: AdminAppState,
                raw: Option<String>,
                resp: Response,
            |
                parsed_evaluation_query(raw_query_view(raw)) == Some(q_ok)
                    && evaluation_snapshot_of(state) is Some
                    && evaluation_snapshot_of(state)->0.products@ == seq![c_pend]
                    && evaluation_snapshot_of(state)->0.manual_buckets@
                        == Seq::<ManualWorkBucket>::empty()
                    && evaluation_snapshot_of(state)->0.work_counts@
                        == Seq::<WorkProductCount>::empty()
                    && (forall|p: EvaluationRecordsPage|
                        #[trigger] response_is_200_evaluation_page(
                            evaluation_snapshot_of(state)->0,
                            p,
                            resp,
                        ) ==> p.items@.len() > 0) implies
                #[trigger] evaluation_handler_returns_400_500_or_verified_200_page(state, raw, resp)
                by {}
        }
    }

    /// pdd_refute: a snapshot with unsorted products is not well-formed.
    #[cfg(pdd_refute = "admin_unsorted_snapshot_rejected")]
    #[test]
    fn refute_unsorted_snapshot_rejected() {
        proof {
            let p1 = EvaluationCandidateProduct {
                product_id: 1,
                work_id: None,
                status: ReviewStatus::Completed,
            };
            let p2 = EvaluationCandidateProduct {
                product_id: 2,
                work_id: None,
                status: ReviewStatus::Completed,
            };
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == seq![p2, p1]
                    && snap.manual_buckets@ == Seq::<ManualWorkBucket>::empty()
                    && snap.work_counts@ == Seq::<WorkProductCount>::empty() implies
                #[trigger] snapshot_is_well_formed(snap) by {}
        }
    }

    /// pdd_refute: a snapshot with duplicate manual_buckets work_id is not well-formed.
    #[cfg(pdd_refute = "admin_duplicate_manual_bucket_snapshot_rejected")]
    #[test]
    fn refute_duplicate_manual_bucket_snapshot_rejected() {
        proof {
            let w1 = WorkIdBytes { bytes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] };
            let m1 = ManualWorkBucket { work_id: w1, bucket: EvaluationBucket::Popular };
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == Seq::<EvaluationCandidateProduct>::empty()
                    && snap.manual_buckets@ == seq![m1, m1]
                    && snap.work_counts@ == Seq::<WorkProductCount>::empty() implies
                #[trigger] snapshot_is_well_formed(snap) by {}
        }
    }

    /// pdd_refute: a snapshot with duplicate work_counts work_id is not well-formed.
    #[cfg(pdd_refute = "admin_duplicate_work_count_snapshot_rejected")]
    #[test]
    fn refute_duplicate_work_count_snapshot_rejected() {
        proof {
            let w1 = WorkIdBytes { bytes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] };
            let c1 = WorkProductCount { work_id: w1, product_count: 10 };
            assert forall|snap: EvaluationSnapshot|
                snap.products@ == Seq::<EvaluationCandidateProduct>::empty()
                    && snap.manual_buckets@ == Seq::<ManualWorkBucket>::empty()
                    && snap.work_counts@ == seq![c1, c1] implies
                #[trigger] snapshot_is_well_formed(snap) by {}
        }
    }

    } // verus!
}
