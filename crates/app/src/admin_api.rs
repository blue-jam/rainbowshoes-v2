//! HTTP handlers, RFC 9457 error formatting, strict parsing, and OpenAPI schemas for `/api/v1/admin`
//! (plans/m3-review.md).

use std::collections::{HashMap, HashSet};

use axum::body::Bytes;
use axum::extract::{Path, RawQuery, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use rainbowshoes_domain::review::{
    BucketSource, EvaluationBucket, EvaluationBucketFilter, EvaluationCandidateProduct,
    EvaluationRecordsPage, EvaluationRecordsQuerySpec, ManualWorkBucket, ReviewStatus, WorkIdBytes,
    WorkProductCount, resolve_work_bucket,
};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use unicode_normalization::UnicodeNormalization;
use utoipa::ToSchema;

use crate::admin::AdminAppState;
use crate::admin_highlights::{HighlightCandidate, HighlightRange, compute_highlights};
use crate::admin_store::{
    self, AddManualCharacterOutcome, BucketMutationOutcome, CompleteReviewOutcome,
    DeleteManualCharacterOutcome, JudgeOutcome, ProductCandidateRow,
};

/// RFC 9457 Problem Details payload (`application/problem+json`).
#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct ProblemDetails {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
    pub instance: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct AdminProductSummary {
    pub product_id: String,
    pub name: String,
    pub work_id: Option<String>,
    pub work_name: Option<String>,
    pub review_status: String,
    pub candidate_count: i64,
    pub unjudged_count: i64,
    pub completed_at: Option<String>,
    pub completed_by: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct AdminProductListResponse {
    pub items: Vec<AdminProductSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct AdminCandidateItem {
    pub subject: String,
    pub subject_type: String,
    pub name: String,
    pub term: String,
    pub kind: String,
    pub field: String,
    pub judgement: Option<String>,
    pub judged_at: Option<String>,
    pub added_manually: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct AdminProductDetailResponse {
    pub product_id: String,
    pub name: String,
    pub detail_text: Option<String>,
    pub work_id: Option<String>,
    pub work_name: Option<String>,
    pub review_status: String,
    pub completed_at: Option<String>,
    pub completed_by: Option<String>,
    pub candidates: Vec<AdminCandidateItem>,
    pub highlights: Vec<HighlightRange>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct AdminCharacterWork {
    pub work_id: String,
    pub work_name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct AdminCharacterItem {
    pub character_id: String,
    pub name: String,
    pub works: Vec<AdminCharacterWork>,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct AdminCharacterSearchResponse {
    pub items: Vec<AdminCharacterItem>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AddManualCharacterRequest {
    pub character_id: String,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SetEvaluationBucketRequest {
    pub bucket: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyJsonObject {}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct EvaluationByBucketCounts {
    pub popular: i64,
    pub few_shot: i64,
    pub exclude_from_training: i64,
    pub no_work: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct EvaluationWorkSummary {
    pub work_id: String,
    pub work_name: String,
    pub product_count: i64,
    pub completed_count: i64,
    pub bucket: String,
    pub bucket_source: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct EvaluationSummaryResponse {
    pub completed_total: i64,
    pub by_bucket: EvaluationByBucketCounts,
    pub works: Vec<EvaluationWorkSummary>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct EvaluationRecordItem {
    pub product_id: String,
    pub name: String,
    pub detail_text: Option<String>,
    pub work_id: Option<String>,
    pub work_name: Option<String>,
    pub bucket: Option<String>,
    pub bucket_source: Option<String>,
    pub completed_at: Option<String>,
    pub completed_by: Option<String>,
    pub approved_character_ids: Vec<String>,
    pub rejected_character_ids: Vec<String>,
    pub approved_group_ids: Vec<String>,
    pub rejected_group_ids: Vec<String>,
    pub manually_added_character_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct EvaluationRecordsResponse {
    pub items: Vec<EvaluationRecordItem>,
    pub next_cursor: Option<String>,
}

/// Parsed canonical UUID with both raw 16-byte big-endian and `u128` forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedUuid {
    pub bytes: [u8; 16],
    pub value: u128,
    pub canonical: String,
}

/// Per-product metadata kept beside the verified evaluation snapshot.
pub struct EvaluationProductMetadata {
    pub product_id: String,
    pub name: String,
    pub detail_text: Option<String>,
    pub work_id: Option<String>,
    pub work_name: Option<String>,
    pub completed_at: Option<String>,
    pub completed_by: Option<String>,
    pub approved_character_ids: Vec<String>,
    pub rejected_character_ids: Vec<String>,
    pub approved_group_ids: Vec<String>,
    pub rejected_group_ids: Vec<String>,
    pub manually_added_character_ids: Vec<String>,
}

/// Converts a status code and detail message into an RFC 9457 `application/problem+json` response.
pub fn problem_response(status: StatusCode, detail: impl Into<String>, instance: &str) -> Response {
    let body = ProblemDetails {
        kind: "about:blank".to_owned(),
        title: status.canonical_reason().unwrap_or("Error").to_owned(),
        status: status.as_u16(),
        detail: detail.into(),
        instance: instance.to_owned(),
    };
    let json = serde_json::to_vec(&body).unwrap_or_else(|_| {
        b"{\"type\":\"about:blank\",\"title\":\"Internal Server Error\",\"status\":500,\"detail\":\"failed to serialize error\",\"instance\":\"\"}".to_vec()
    });
    let mut response = (status, json).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    response
}

fn json_response<T: Serialize>(status: StatusCode, value: &T, instance: &str) -> Response {
    match serde_json::to_vec(value) {
        Ok(bytes) => {
            let mut response = (status, bytes).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            response
        }
        Err(error) => {
            tracing::error!(%error, "Failed to serialize admin API JSON response");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to serialize response",
                instance,
            )
        }
    }
}

/// Builds the 401 Unauthorized response with `WWW-Authenticate: Basic realm="admin"` and logs the
/// failure without ever emitting credentials.
pub fn unauthorized_problem_response(req: &Request) -> Response {
    let path = req.uri().path().to_owned();
    let reason = if req.headers().get(header::AUTHORIZATION).is_none() {
        "missing_authorization_header"
    } else {
        "invalid_credentials"
    };
    tracing::warn!(
        method = %req.method(),
        path = %path,
        reason,
        "Admin Basic authentication failed"
    );
    let mut response = problem_response(
        StatusCode::UNAUTHORIZED,
        "Valid Basic authentication credentials are required",
        &path,
    );
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"admin\""),
    );
    response
}

/// Constant-time comparison of two byte slices without early return on length mismatch.
fn constant_time_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = 0;
    for i in 0..max_len {
        let x = if i < a.len() { a[i] } else { 0 };
        let y = if i < b.len() { b[i] } else { 0 };
        diff |= x ^ y;
    }
    let len_eq = (a.len() as u64).ct_eq(&(b.len() as u64));
    let bytes_eq = diff.ct_eq(&0u8);
    bool::from(len_eq & bytes_eq)
}

/// Validates the request's `Authorization` header against the configured Basic credentials.
/// Follows RFC 9110/7617: ASCII case-insensitive `Basic` scheme, standard Base64 decode,
/// `split_once(':')` (allowing `:` in passwords), and constant-time comparison.
pub fn verify_basic_auth_header(
    req: &Request,
    expected_user: &str,
    expected_password: &str,
) -> bool {
    let mut headers = req.headers().get_all(header::AUTHORIZATION).iter();
    let Some(header_value) = headers.next() else {
        return false;
    };
    if headers.next().is_some() {
        return false;
    }
    let Ok(raw) = header_value.to_str() else {
        return false;
    };
    let Some((scheme, rest)) = raw.split_once(' ') else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("basic") {
        return false;
    }
    let token = rest.trim_start_matches(' ');
    if token.is_empty() || token.bytes().any(|b| b.is_ascii_whitespace()) {
        return false;
    }
    let Ok(decoded_bytes) = base64::engine::general_purpose::STANDARD.decode(token) else {
        return false;
    };
    let Ok(decoded) = std::str::from_utf8(&decoded_bytes) else {
        return false;
    };
    let Some((user, password)) = decoded.split_once(':') else {
        return false;
    };
    let user_ok = constant_time_eq_bytes(user.as_bytes(), expected_user.as_bytes());
    let password_ok = constant_time_eq_bytes(password.as_bytes(), expected_password.as_bytes());
    user_ok & password_ok
}

fn is_rfc9110_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn is_rfc9110_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(is_rfc9110_tchar)
}

fn is_rfc9110_quoted_string(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'"' || bytes[bytes.len() - 1] != b'"' {
        return false;
    }
    let mut i = 1;
    let end = bytes.len() - 1;
    while i < end {
        let b = bytes[i];
        if b == b'\\' {
            if i + 1 >= end {
                return false;
            }
            let escaped = bytes[i + 1];
            if !(escaped == b'\t'
                || escaped == b' '
                || (0x21..=0x7e).contains(&escaped)
                || escaped >= 0x80)
            {
                return false;
            }
            i += 2;
        } else if b == b'"' {
            return false;
        } else if b == b'\t' || b == b' ' || (0x21..=0x7e).contains(&b) || b >= 0x80 {
            i += 1;
        } else {
            return false;
        }
    }
    true
}

/// Validates RFC 9110 `Content-Type` header for `application/json` (case-insensitive `type/subtype`,
/// optional valid parameters like `; charset=utf-8`).
pub fn is_valid_json_content_type(raw: &str) -> bool {
    let (media_type, mut parameters) = raw.split_once(';').unwrap_or((raw, ""));
    if !media_type
        .trim_matches([' ', '\t'])
        .eq_ignore_ascii_case("application/json")
    {
        return false;
    }
    if !raw.contains(';') {
        return true;
    }

    loop {
        let Some((name, remainder)) = parameters.trim_start_matches([' ', '\t']).split_once('=')
        else {
            return false;
        };
        if !is_rfc9110_token(name) {
            return false;
        }
        let end = if let Some(quoted) = remainder.strip_prefix('"') {
            let mut escaped = false;
            let Some((closing, _)) = quoted.bytes().enumerate().find(|&(_, byte)| {
                let closes = byte == b'"' && !escaped;
                escaped = byte == b'\\' && !escaped;
                closes
            }) else {
                return false;
            };
            closing + 2
        } else {
            remainder.find([';', ' ', '\t']).unwrap_or(remainder.len())
        };
        let (value, tail) = remainder.split_at(end);
        if !is_rfc9110_token(value) && !is_rfc9110_quoted_string(value) {
            return false;
        }
        let tail = tail.trim_start_matches([' ', '\t']);
        if tail.is_empty() {
            return true;
        }
        let Some(next) = tail.strip_prefix(';') else {
            return false;
        };
        parameters = next;
    }
}

/// Middleware mounted inside `require_admin_basic_auth`: enforces `Content-Type: application/json`
/// (with optional RFC 9110 parameters) on `POST` and `PUT` requests, returning `415` before any
/// handler extractor runs. `DELETE` is excluded per CORS non-simple method policy.
pub async fn require_json_content_type(req: Request, next: Next) -> Response {
    if matches!(*req.method(), Method::POST | Method::PUT) {
        let path = req.uri().path().to_owned();
        let mut headers = req.headers().get_all(header::CONTENT_TYPE).iter();
        let valid = match (headers.next(), headers.next()) {
            (Some(val), None) => val.to_str().is_ok_and(is_valid_json_content_type),
            _ => false,
        };
        if !valid {
            return problem_response(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "Content-Type must be application/json",
                &path,
            );
        }
    }
    let path = req.uri().path().to_owned();
    let response = next.run(req).await;
    let status = response.status();
    if !(status.is_client_error() || status.is_server_error())
        || response.headers().get(header::CONTENT_TYPE)
            == Some(&HeaderValue::from_static("application/problem+json"))
    {
        return response;
    }

    // Axum may reject a request before calling the handler, such as for an oversized body.
    let (status, detail) = match status {
        StatusCode::PAYLOAD_TOO_LARGE => (StatusCode::BAD_REQUEST, "Request body is too large"),
        _ => (
            status,
            status.canonical_reason().unwrap_or("Request failed"),
        ),
    };
    let mut problem = problem_response(status, detail, &path);
    if let Some(allow) = response.headers().get(header::ALLOW) {
        problem.headers_mut().insert(header::ALLOW, allow.clone());
    }
    problem
}

/// Fallback for unmatched paths under `/api/v1/admin` (runs inside auth middleware).
pub async fn admin_not_found(req: Request) -> Response {
    problem_response(
        StatusCode::NOT_FOUND,
        "Admin API endpoint not found",
        req.uri().path(),
    )
}

/// Parses a canonical hyphenated UUID (`8-4-4-4-12` hex).
pub fn parse_uuid(input: &str) -> Option<ParsedUuid> {
    let bytes = input.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    if bytes[8] != b'-' || bytes[13] != b'-' || bytes[18] != b'-' || bytes[23] != b'-' {
        return None;
    }
    let mut out = [0u8; 16];
    let mut out_idx = 0usize;
    let mut i = 0usize;
    while i < 36 {
        if bytes[i] == b'-' {
            i += 1;
            continue;
        }
        let hi = hex_nibble(bytes[i])?;
        let lo = hex_nibble(bytes[i + 1])?;
        out[out_idx] = (hi << 4) | lo;
        out_idx += 1;
        i += 2;
    }
    let value = u128::from_be_bytes(out);
    let canonical = format_uuid_bytes(&out);
    Some(ParsedUuid {
        bytes: out,
        value,
        canonical,
    })
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn format_uuid_bytes(bytes: &[u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(36);
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(idx, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

pub fn format_uuid_u128(value: u128) -> String {
    format_uuid_bytes(&value.to_be_bytes())
}

fn parse_query_pairs(
    raw: Option<&str>,
    allowed_keys: &[&str],
    allow_empty_keys: &[&str],
) -> Result<HashMap<String, String>, String> {
    let mut map = HashMap::new();
    let Some(raw) = raw else {
        return Ok(map);
    };
    if raw.is_empty() {
        return Ok(map);
    }
    for segment in raw.split('&') {
        if segment.is_empty() {
            return Err("Empty query parameter segment is not allowed".to_owned());
        }
        let mut parsed = form_urlencoded::parse(segment.as_bytes());
        let Some((key, value)) = parsed.next() else {
            return Err("Malformed query parameter".to_owned());
        };
        if parsed.next().is_some() {
            return Err("Malformed query parameter".to_owned());
        }
        let key_str = key.into_owned();
        if !allowed_keys.contains(&key_str.as_str()) {
            return Err(format!("Unknown query parameter: {key_str}"));
        }
        if map.contains_key(&key_str) {
            return Err(format!("Duplicate query parameter: {key_str}"));
        }
        let val_str = value.into_owned();
        if val_str.is_empty() && !allow_empty_keys.contains(&key_str.as_str()) {
            return Err(format!("Query parameter '{key_str}' must not be empty"));
        }
        map.insert(key_str, val_str);
    }
    Ok(map)
}

fn parse_limit(raw: Option<&String>, default: usize, max: usize) -> Result<usize, String> {
    let Some(s) = raw else {
        return Ok(default);
    };
    if !s.bytes().all(|b| b.is_ascii_digit()) || s.is_empty() {
        return Err(format!("Invalid limit: {s}"));
    }
    let parsed: usize = s.parse().map_err(|_| format!("Invalid limit: {s}"))?;
    if parsed < 1 || parsed > max {
        return Err(format!("limit must be between 1 and {max}"));
    }
    Ok(parsed)
}

fn parse_empty_or_empty_json_object(body: &Bytes) -> Result<(), String> {
    if body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(());
    }
    serde_json::from_slice::<EmptyJsonObject>(body)
        .map(|_| ())
        .map_err(|_| "Request body must be empty or an empty JSON object {}".to_owned())
}

pub fn parse_evaluation_bucket_name(name: &str) -> Option<EvaluationBucket> {
    match name {
        "popular" => Some(EvaluationBucket::Popular),
        "few_shot" => Some(EvaluationBucket::FewShot),
        "exclude_from_training" => Some(EvaluationBucket::ExcludeFromTraining),
        _ => None,
    }
}

pub fn evaluation_bucket_name(bucket: EvaluationBucket) -> &'static str {
    match bucket {
        EvaluationBucket::Popular => "popular",
        EvaluationBucket::FewShot => "few_shot",
        EvaluationBucket::ExcludeFromTraining => "exclude_from_training",
    }
}

pub fn bucket_source_name(source: BucketSource) -> &'static str {
    match source {
        BucketSource::Auto => "auto",
        BucketSource::Manual => "manual",
    }
}

/// Parses and validates query parameters for `GET /api/v1/admin/evaluation/records`.
pub fn parse_evaluation_records_query_runtime(
    raw: Option<&str>,
) -> Result<EvaluationRecordsQuerySpec, String> {
    let params = parse_query_pairs(raw, &["cursor", "limit", "bucket"], &[])?;
    let cursor = match params.get("cursor") {
        None => None,
        Some(c) => Some(
            parse_uuid(c)
                .ok_or_else(|| format!("Invalid cursor UUID: {c}"))?
                .value,
        ),
    };
    let limit = parse_limit(params.get("limit"), 100, 500)?;
    let bucket = match params.get("bucket").map(String::as_str) {
        None => EvaluationBucketFilter::Any,
        Some("no_work") => EvaluationBucketFilter::NoWork,
        Some(other) => EvaluationBucketFilter::Bucket(
            parse_evaluation_bucket_name(other)
                .ok_or_else(|| format!("Invalid bucket filter: {other}"))?,
        ),
    };
    Ok(EvaluationRecordsQuerySpec {
        cursor,
        limit,
        bucket,
    })
}

/// Loads the evaluation snapshot in a single `REPEATABLE READ READ ONLY` transaction and converts
/// it into the Verus-verifiable domain representation plus metadata map.
pub async fn load_evaluation_snapshot_runtime(
    state: &AdminAppState,
) -> anyhow::Result<(
    Vec<EvaluationCandidateProduct>,
    Vec<ManualWorkBucket>,
    Vec<WorkProductCount>,
    Vec<EvaluationProductMetadata>,
)> {
    let raw = admin_store::load_raw_evaluation_snapshot(state.db.pool()).await?;

    let mut approved_chars: HashMap<String, Vec<String>> = HashMap::new();
    let mut rejected_chars: HashMap<String, Vec<String>> = HashMap::new();
    let mut manual_chars: HashMap<String, Vec<String>> = HashMap::new();
    for row in raw.character_judgements {
        if row.judgement == "approved" {
            approved_chars
                .entry(row.product_id.clone())
                .or_default()
                .push(row.character_id.clone());
            if row.added_manually {
                manual_chars
                    .entry(row.product_id)
                    .or_default()
                    .push(row.character_id);
            }
        } else if row.judgement == "rejected" {
            rejected_chars
                .entry(row.product_id)
                .or_default()
                .push(row.character_id);
        }
    }

    let mut approved_groups: HashMap<String, Vec<String>> = HashMap::new();
    let mut rejected_groups: HashMap<String, Vec<String>> = HashMap::new();
    for row in raw.group_judgements {
        if row.judgement == "approved" {
            approved_groups
                .entry(row.product_id)
                .or_default()
                .push(row.group_id);
        } else if row.judgement == "rejected" {
            rejected_groups
                .entry(row.product_id)
                .or_default()
                .push(row.group_id);
        }
    }

    let mut products = Vec::with_capacity(raw.products.len());
    let mut metadata = Vec::with_capacity(raw.products.len());
    for row in raw.products {
        let parsed_pid = parse_uuid(&row.product_id)
            .ok_or_else(|| anyhow::anyhow!("Invalid product UUID in DB: {}", row.product_id))?;
        let work_id = match row.work_id.as_deref() {
            None => None,
            Some(w) => {
                let parsed =
                    parse_uuid(w).ok_or_else(|| anyhow::anyhow!("Invalid work UUID in DB: {w}"))?;
                Some(WorkIdBytes {
                    bytes: parsed.bytes,
                })
            }
        };
        let status = match row.review_status.as_str() {
            "completed" => ReviewStatus::Completed,
            _ => ReviewStatus::Pending,
        };
        products.push(EvaluationCandidateProduct {
            product_id: parsed_pid.value,
            work_id,
            status,
        });
        let pid_key = row.product_id.clone();
        metadata.push(EvaluationProductMetadata {
            product_id: row.product_id,
            name: row.name,
            detail_text: row.detail_text,
            work_id: row.work_id,
            work_name: row.work_name,
            completed_at: row.completed_at,
            completed_by: row.completed_by,
            approved_character_ids: approved_chars.remove(&pid_key).unwrap_or_default(),
            rejected_character_ids: rejected_chars.remove(&pid_key).unwrap_or_default(),
            approved_group_ids: approved_groups.remove(&pid_key).unwrap_or_default(),
            rejected_group_ids: rejected_groups.remove(&pid_key).unwrap_or_default(),
            manually_added_character_ids: manual_chars.remove(&pid_key).unwrap_or_default(),
        });
    }

    let mut manual_buckets = Vec::with_capacity(raw.manual_buckets.len());
    let mut seen_manual = HashSet::new();
    for row in raw.manual_buckets {
        let parsed = parse_uuid(&row.work_id)
            .ok_or_else(|| anyhow::anyhow!("Invalid work UUID in evaluation_buckets"))?;
        let bucket = parse_evaluation_bucket_name(&row.bucket)
            .ok_or_else(|| anyhow::anyhow!("Invalid bucket name in DB: {}", row.bucket))?;
        if seen_manual.insert(parsed.bytes) {
            manual_buckets.push(ManualWorkBucket {
                work_id: WorkIdBytes {
                    bytes: parsed.bytes,
                },
                bucket,
            });
        }
    }

    let mut work_counts = Vec::with_capacity(raw.work_counts.len());
    let mut seen_counts = HashSet::new();
    for row in raw.work_counts {
        let parsed = parse_uuid(&row.work_id)
            .ok_or_else(|| anyhow::anyhow!("Invalid work UUID in product counts"))?;
        let count = u64::try_from(row.product_count)
            .map_err(|_| anyhow::anyhow!("Negative work product count"))?;
        if seen_counts.insert(parsed.bytes) {
            work_counts.push(WorkProductCount {
                work_id: WorkIdBytes {
                    bytes: parsed.bytes,
                },
                product_count: count,
            });
        }
    }

    Ok((products, manual_buckets, work_counts, metadata))
}

/// Serializes the verified `EvaluationRecordsPage` into a `200 OK` JSON response.
pub fn build_evaluation_records_200_runtime(
    metadata: &[EvaluationProductMetadata],
    page: &EvaluationRecordsPage,
) -> Response {
    let mut items = Vec::with_capacity(page.items.len());
    for selected in &page.items {
        let meta = &metadata[selected.source_index];
        items.push(EvaluationRecordItem {
            product_id: meta.product_id.clone(),
            name: meta.name.clone(),
            detail_text: meta.detail_text.clone(),
            work_id: meta.work_id.clone(),
            work_name: meta.work_name.clone(),
            bucket: selected
                .resolved
                .bucket
                .map(|b| evaluation_bucket_name(b).to_owned()),
            bucket_source: selected
                .resolved
                .source
                .map(|s| bucket_source_name(s).to_owned()),
            completed_at: meta.completed_at.clone(),
            completed_by: meta.completed_by.clone(),
            approved_character_ids: meta.approved_character_ids.clone(),
            rejected_character_ids: meta.rejected_character_ids.clone(),
            approved_group_ids: meta.approved_group_ids.clone(),
            rejected_group_ids: meta.rejected_group_ids.clone(),
            manually_added_character_ids: meta.manually_added_character_ids.clone(),
        });
    }
    let response = EvaluationRecordsResponse {
        items,
        next_cursor: page.next_cursor.map(format_uuid_u128),
    };
    json_response(
        StatusCode::OK,
        &response,
        "/api/v1/admin/evaluation/records",
    )
}

fn candidate_row_to_item(row: ProductCandidateRow) -> AdminCandidateItem {
    AdminCandidateItem {
        subject: row.subject,
        subject_type: row.subject_type,
        name: row.name,
        term: row.term,
        kind: row.kind,
        field: row.field,
        judgement: row.judgement,
        judged_at: row.judged_at,
        added_manually: row.added_manually,
    }
}

/// Lists products for admin review with optional status filter and cursor pagination.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    get,
    path = "/products",
    params(
        ("status" = Option<String>, Query, description = "pending or completed"),
        ("cursor" = Option<String>, Query, description = "Last product_id UUID from previous page"),
        ("limit" = Option<usize>, Query, description = "Page size (1..=100, default 50)")
    ),
    responses(
        (status = 200, description = "Product list", body = AdminProductListResponse),
        (status = 400, description = "Invalid query parameter", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn list_products(state: State<AdminAppState>, query: RawQuery) -> Response {
    let instance = "/api/v1/admin/products";
    let params = match parse_query_pairs(query.0.as_deref(), &["status", "cursor", "limit"], &[]) {
        Ok(p) => p,
        Err(detail) => return problem_response(StatusCode::BAD_REQUEST, detail, instance),
    };
    let status = match params.get("status").map(String::as_str) {
        None => None,
        Some("pending") => Some("pending"),
        Some("completed") => Some("completed"),
        Some(other) => {
            return problem_response(
                StatusCode::BAD_REQUEST,
                format!("Invalid status: {other}"),
                instance,
            );
        }
    };
    let cursor = match params.get("cursor") {
        None => None,
        Some(c) => match parse_uuid(c) {
            Some(parsed) => Some(parsed.canonical),
            None => {
                return problem_response(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid cursor UUID: {c}"),
                    instance,
                );
            }
        },
    };
    let limit = match parse_limit(params.get("limit"), 50, 100) {
        Ok(l) => l,
        Err(detail) => return problem_response(StatusCode::BAD_REQUEST, detail, instance),
    };

    match admin_store::list_products(state.0.db.pool(), status, cursor.as_deref(), limit as i64)
        .await
    {
        Ok(mut rows) => {
            let has_more = rows.len() > limit;
            if has_more {
                rows.truncate(limit);
            }
            let next_cursor = if has_more {
                rows.last().map(|r| r.product_id.clone())
            } else {
                None
            };
            let items = rows
                .into_iter()
                .map(|r| AdminProductSummary {
                    product_id: r.product_id,
                    name: r.name,
                    work_id: r.work_id,
                    work_name: r.work_name,
                    review_status: r.review_status,
                    candidate_count: r.candidate_count,
                    unjudged_count: r.unjudged_count,
                    completed_at: r.completed_at,
                    completed_by: r.completed_by,
                })
                .collect();
            json_response(
                StatusCode::OK,
                &AdminProductListResponse { items, next_cursor },
                instance,
            )
        }
        Err(error) => {
            tracing::error!(%error, "Failed to list admin products");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load products",
                instance,
            )
        }
    }
}

/// Gets detailed product information, candidates, and UTF-16 highlight ranges.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    get,
    path = "/products/{product_id}",
    params(
        ("product_id" = String, Path, description = "Product UUID")
    ),
    responses(
        (status = 200, description = "Product detail", body = AdminProductDetailResponse),
        (status = 400, description = "Invalid product_id or query", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 404, description = "Product not found", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn get_product_detail(
    state: State<AdminAppState>,
    path: Path<String>,
    query: RawQuery,
) -> Response {
    let instance = format!("/api/v1/admin/products/{}", path.0);
    if let Err(detail) = parse_query_pairs(query.0.as_deref(), &[], &[]) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    let Some(parsed_id) = parse_uuid(&path.0) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid product_id UUID: {}", path.0),
            &instance,
        );
    };

    match admin_store::get_product_detail(state.0.db.pool(), &parsed_id.canonical).await {
        Ok(Some((product, candidate_rows))) => {
            let highlight_inputs: Vec<HighlightCandidate<'_>> = candidate_rows
                .iter()
                .map(|c| HighlightCandidate {
                    field: &c.field,
                    term: &c.term,
                    added_manually: c.added_manually,
                })
                .collect();
            let highlights = compute_highlights(
                &product.name,
                product.detail_text.as_deref(),
                &highlight_inputs,
            );
            let candidates = candidate_rows
                .into_iter()
                .map(candidate_row_to_item)
                .collect();
            json_response(
                StatusCode::OK,
                &AdminProductDetailResponse {
                    product_id: product.product_id,
                    name: product.name,
                    detail_text: product.detail_text,
                    work_id: product.work_id,
                    work_name: product.work_name,
                    review_status: product.review_status,
                    completed_at: product.completed_at,
                    completed_by: product.completed_by,
                    candidates,
                    highlights,
                },
                &instance,
            )
        }
        Ok(None) => problem_response(StatusCode::NOT_FOUND, "Product not found", &instance),
        Err(error) => {
            tracing::error!(%error, product_id = %parsed_id.canonical, "Failed to load admin product detail");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load product detail",
                &instance,
            )
        }
    }
}

fn build_like_pattern(raw_query: &str) -> Option<String> {
    let normalized: String = raw_query.nfkc().collect();
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut escaped = String::with_capacity(trimmed.len() + 2);
    escaped.push('%');
    for ch in trimmed.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            other => escaped.push(other),
        }
    }
    escaped.push('%');
    Some(escaped)
}

/// Searches registered characters by name/alias and optional work ID.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    get,
    path = "/characters",
    params(
        ("query" = Option<String>, Query, description = "Substring search (NFKC normalized; empty/whitespace treated as unset)"),
        ("work_id" = Option<String>, Query, description = "Filter by primary or secondary work UUID"),
        ("cursor" = Option<String>, Query, description = "Last character_id UUID from previous page"),
        ("limit" = Option<usize>, Query, description = "Page size (1..=100, default 20)")
    ),
    responses(
        (status = 200, description = "Matching characters", body = AdminCharacterSearchResponse),
        (status = 400, description = "Invalid query parameter", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn search_characters(state: State<AdminAppState>, query: RawQuery) -> Response {
    let instance = "/api/v1/admin/characters";
    let params = match parse_query_pairs(
        query.0.as_deref(),
        &["query", "work_id", "cursor", "limit"],
        &["query"],
    ) {
        Ok(p) => p,
        Err(detail) => return problem_response(StatusCode::BAD_REQUEST, detail, instance),
    };
    let like_pattern = params.get("query").and_then(|q| build_like_pattern(q));
    let work_id = match params.get("work_id") {
        None => None,
        Some(w) => match parse_uuid(w) {
            Some(parsed) => Some(parsed.canonical),
            None => {
                return problem_response(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid work_id UUID: {w}"),
                    instance,
                );
            }
        },
    };
    let cursor = match params.get("cursor") {
        None => None,
        Some(c) => match parse_uuid(c) {
            Some(parsed) => Some(parsed.canonical),
            None => {
                return problem_response(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid cursor UUID: {c}"),
                    instance,
                );
            }
        },
    };
    let limit = match parse_limit(params.get("limit"), 20, 100) {
        Ok(l) => l,
        Err(detail) => return problem_response(StatusCode::BAD_REQUEST, detail, instance),
    };

    match admin_store::search_characters(
        state.0.db.pool(),
        like_pattern.as_deref(),
        work_id.as_deref(),
        cursor.as_deref(),
        limit as i64,
    )
    .await
    {
        Ok((mut rows, mut works_map, mut aliases_map)) => {
            let has_more = rows.len() > limit;
            if has_more {
                rows.truncate(limit);
            }
            let next_cursor = if has_more {
                rows.last().map(|r| r.character_id.clone())
            } else {
                None
            };
            let items = rows
                .into_iter()
                .map(|r| {
                    let works = works_map
                        .remove(&r.character_id)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|(work_id, work_name)| AdminCharacterWork { work_id, work_name })
                        .collect();
                    let aliases = aliases_map.remove(&r.character_id).unwrap_or_default();
                    AdminCharacterItem {
                        character_id: r.character_id,
                        name: r.name,
                        works,
                        aliases,
                    }
                })
                .collect();
            json_response(
                StatusCode::OK,
                &AdminCharacterSearchResponse { items, next_cursor },
                instance,
            )
        }
        Err(error) => {
            tracing::error!(%error, "Failed to search admin characters");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to search characters",
                instance,
            )
        }
    }
}

async fn handle_judge_candidate(
    state: AdminAppState,
    product_id_raw: String,
    subject_raw: String,
    query: RawQuery,
    body: Bytes,
    action: &'static str,
    target_judgement: &'static str,
) -> Response {
    let instance =
        format!("/api/v1/admin/products/{product_id_raw}/candidates/{subject_raw}/{action}");
    if let Err(detail) = parse_query_pairs(query.0.as_deref(), &[], &[]) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    if let Err(detail) = parse_empty_or_empty_json_object(&body) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    let Some(product_id) = parse_uuid(&product_id_raw) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid product_id UUID: {product_id_raw}"),
            &instance,
        );
    };
    let Some(subject) = parse_uuid(&subject_raw) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid subject UUID: {subject_raw}"),
            &instance,
        );
    };

    match admin_store::judge_candidate(
        state.db.pool(),
        &product_id.canonical,
        &subject.canonical,
        target_judgement,
    )
    .await
    {
        Ok(JudgeOutcome::Updated) => StatusCode::NO_CONTENT.into_response(),
        Ok(JudgeOutcome::ProductNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Product not found", &instance)
        }
        Ok(JudgeOutcome::CandidateNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Candidate not found", &instance)
        }
        Ok(JudgeOutcome::ConflictCompleted) => problem_response(
            StatusCode::CONFLICT,
            "Completed product reviews cannot be modified",
            &instance,
        ),
        Ok(JudgeOutcome::ConflictManualReject) => problem_response(
            StatusCode::CONFLICT,
            "Manually added characters cannot be rejected; use DELETE to remove them",
            &instance,
        ),
        Ok(JudgeOutcome::ConflictAmbiguousSubject) => problem_response(
            StatusCode::CONFLICT,
            "Subject UUID exists in both character and group candidates",
            &instance,
        ),
        Err(error) => {
            tracing::error!(%error, product_id = %product_id.canonical, subject = %subject.canonical, "Failed to update candidate judgement");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update candidate judgement",
                &instance,
            )
        }
    }
}

/// Approves a character or group candidate on a pending product.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    post,
    path = "/products/{product_id}/candidates/{subject}/approve",
    params(
        ("product_id" = String, Path, description = "Product UUID"),
        ("subject" = String, Path, description = "Character or group UUID")
    ),
    responses(
        (status = 204, description = "Candidate approved"),
        (status = 400, description = "Invalid input", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 404, description = "Product or candidate not found", body = ProblemDetails),
        (status = 409, description = "Review completed or conflict", body = ProblemDetails),
        (status = 415, description = "Content-Type must be application/json", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn approve_candidate(
    state: State<AdminAppState>,
    path: Path<(String, String)>,
    query: RawQuery,
    body: Bytes,
) -> Response {
    handle_judge_candidate(
        state.0, path.0.0, path.0.1, query, body, "approve", "approved",
    )
    .await
}

/// Rejects a non-manual character or group candidate on a pending product.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    post,
    path = "/products/{product_id}/candidates/{subject}/reject",
    params(
        ("product_id" = String, Path, description = "Product UUID"),
        ("subject" = String, Path, description = "Character or group UUID")
    ),
    responses(
        (status = 204, description = "Candidate rejected"),
        (status = 400, description = "Invalid input", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 404, description = "Product or candidate not found", body = ProblemDetails),
        (status = 409, description = "Review completed, manual character, or conflict", body = ProblemDetails),
        (status = 415, description = "Content-Type must be application/json", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn reject_candidate(
    state: State<AdminAppState>,
    path: Path<(String, String)>,
    query: RawQuery,
    body: Bytes,
) -> Response {
    handle_judge_candidate(
        state.0, path.0.0, path.0.1, query, body, "reject", "rejected",
    )
    .await
}

/// Manually adds a missing character as an approved candidate (`added_manually = true`).
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    post,
    path = "/products/{product_id}/characters",
    params(
        ("product_id" = String, Path, description = "Product UUID")
    ),
    request_body = AddManualCharacterRequest,
    responses(
        (status = 201, description = "Character added", body = AdminCandidateItem),
        (status = 400, description = "Invalid input", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 404, description = "Product or character not found", body = ProblemDetails),
        (status = 409, description = "Review completed or duplicate character", body = ProblemDetails),
        (status = 415, description = "Content-Type must be application/json", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn add_manual_character(
    state: State<AdminAppState>,
    path: Path<String>,
    query: RawQuery,
    body: Bytes,
) -> Response {
    let instance = format!("/api/v1/admin/products/{}/characters", path.0);
    if let Err(detail) = parse_query_pairs(query.0.as_deref(), &[], &[]) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    let Some(product_id) = parse_uuid(&path.0) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid product_id UUID: {}", path.0),
            &instance,
        );
    };
    let req: AddManualCharacterRequest = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem_response(
                StatusCode::BAD_REQUEST,
                "Request body must be JSON object {\"character_id\": \"<UUID>\"}",
                &instance,
            );
        }
    };
    let Some(character_id) = parse_uuid(&req.character_id) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid character_id UUID: {}", req.character_id),
            &instance,
        );
    };

    match admin_store::add_manual_character(
        state.0.db.pool(),
        &product_id.canonical,
        &character_id.canonical,
    )
    .await
    {
        Ok(AddManualCharacterOutcome::Created(row)) => {
            json_response(StatusCode::CREATED, &candidate_row_to_item(row), &instance)
        }
        Ok(AddManualCharacterOutcome::ProductNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Product not found", &instance)
        }
        Ok(AddManualCharacterOutcome::CharacterNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Character not found", &instance)
        }
        Ok(AddManualCharacterOutcome::ConflictCompleted) => problem_response(
            StatusCode::CONFLICT,
            "Completed product reviews cannot be modified",
            &instance,
        ),
        Ok(AddManualCharacterOutcome::ConflictDuplicate) => problem_response(
            StatusCode::CONFLICT,
            "Character is already present on this product",
            &instance,
        ),
        Err(error) => {
            tracing::error!(%error, product_id = %product_id.canonical, character_id = %character_id.canonical, "Failed to add manual character");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to add manual character",
                &instance,
            )
        }
    }
}

/// Removes a manually added character (`added_manually = true`) from a pending product.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    delete,
    path = "/products/{product_id}/characters/{character_id}",
    params(
        ("product_id" = String, Path, description = "Product UUID"),
        ("character_id" = String, Path, description = "Character UUID")
    ),
    responses(
        (status = 204, description = "Manual character removed"),
        (status = 400, description = "Invalid input", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 404, description = "Product or character candidate not found", body = ProblemDetails),
        (status = 409, description = "Review completed or candidate was not added manually", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn delete_manual_character(
    state: State<AdminAppState>,
    path: Path<(String, String)>,
    query: RawQuery,
) -> Response {
    let instance = format!(
        "/api/v1/admin/products/{}/characters/{}",
        path.0.0, path.0.1
    );
    if let Err(detail) = parse_query_pairs(query.0.as_deref(), &[], &[]) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    let Some(product_id) = parse_uuid(&path.0.0) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid product_id UUID: {}", path.0.0),
            &instance,
        );
    };
    let Some(character_id) = parse_uuid(&path.0.1) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid character_id UUID: {}", path.0.1),
            &instance,
        );
    };

    match admin_store::delete_manual_character(
        state.0.db.pool(),
        &product_id.canonical,
        &character_id.canonical,
    )
    .await
    {
        Ok(DeleteManualCharacterOutcome::Deleted) => StatusCode::NO_CONTENT.into_response(),
        Ok(DeleteManualCharacterOutcome::ProductNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Product not found", &instance)
        }
        Ok(DeleteManualCharacterOutcome::CandidateNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Candidate not found", &instance)
        }
        Ok(DeleteManualCharacterOutcome::ConflictCompleted) => problem_response(
            StatusCode::CONFLICT,
            "Completed product reviews cannot be modified",
            &instance,
        ),
        Ok(DeleteManualCharacterOutcome::ConflictNotManual) => problem_response(
            StatusCode::CONFLICT,
            "Only manually added characters can be deleted",
            &instance,
        ),
        Err(error) => {
            tracing::error!(%error, product_id = %product_id.canonical, character_id = %character_id.canonical, "Failed to delete manual character");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete manual character",
                &instance,
            )
        }
    }
}

/// Marks a product review as completed once all candidates are judged.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    post,
    path = "/products/{product_id}/complete",
    params(
        ("product_id" = String, Path, description = "Product UUID")
    ),
    responses(
        (status = 204, description = "Review completed"),
        (status = 400, description = "Invalid input", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 404, description = "Product not found", body = ProblemDetails),
        (status = 409, description = "Unjudged candidates remain", body = ProblemDetails),
        (status = 415, description = "Content-Type must be application/json", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn complete_product_review(
    state: State<AdminAppState>,
    path: Path<String>,
    query: RawQuery,
    body: Bytes,
) -> Response {
    let instance = format!("/api/v1/admin/products/{}/complete", path.0);
    if let Err(detail) = parse_query_pairs(query.0.as_deref(), &[], &[]) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    if let Err(detail) = parse_empty_or_empty_json_object(&body) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    let Some(product_id) = parse_uuid(&path.0) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid product_id UUID: {}", path.0),
            &instance,
        );
    };

    match admin_store::complete_review(
        state.0.db.pool(),
        &product_id.canonical,
        state.0.auth.user(),
    )
    .await
    {
        Ok(CompleteReviewOutcome::Completed) => StatusCode::NO_CONTENT.into_response(),
        Ok(CompleteReviewOutcome::ProductNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Product not found", &instance)
        }
        Ok(CompleteReviewOutcome::ConflictUnjudged) => problem_response(
            StatusCode::CONFLICT,
            "All character and group candidates must be judged before completing review",
            &instance,
        ),
        Err(error) => {
            tracing::error!(%error, product_id = %product_id.canonical, "Failed to complete product review");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to complete product review",
                &instance,
            )
        }
    }
}

/// Returns evaluation completion summary and per-work bucket distribution using `resolve_work_bucket`.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    get,
    path = "/evaluation/summary",
    responses(
        (status = 200, description = "Evaluation summary", body = EvaluationSummaryResponse),
        (status = 400, description = "Unknown query parameter", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn get_evaluation_summary(state: State<AdminAppState>, query: RawQuery) -> Response {
    let instance = "/api/v1/admin/evaluation/summary";
    if let Err(detail) = parse_query_pairs(query.0.as_deref(), &[], &[]) {
        return problem_response(StatusCode::BAD_REQUEST, detail, instance);
    }

    let snapshot = match admin_store::load_evaluation_summary_snapshot(state.0.db.pool()).await {
        Ok(s) => s,
        Err(error) => {
            tracing::error!(%error, "Failed to load evaluation summary snapshot");
            return problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load evaluation summary",
                instance,
            );
        }
    };

    let mut manual_buckets = Vec::with_capacity(snapshot.manual_buckets.len());
    let mut seen_manual = HashSet::new();
    for row in snapshot.manual_buckets {
        let Some(parsed) = parse_uuid(&row.work_id) else {
            return problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Invalid work UUID in evaluation_buckets",
                instance,
            );
        };
        let Some(bucket) = parse_evaluation_bucket_name(&row.bucket) else {
            return problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Invalid bucket name in evaluation_buckets",
                instance,
            );
        };
        if seen_manual.insert(parsed.bytes) {
            manual_buckets.push(ManualWorkBucket {
                work_id: WorkIdBytes {
                    bytes: parsed.bytes,
                },
                bucket,
            });
        }
    }

    let mut work_counts = Vec::with_capacity(snapshot.work_counts.len());
    let mut seen_counts = HashSet::new();
    for row in snapshot.work_counts {
        let Some(parsed) = parse_uuid(&row.work_id) else {
            return problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Invalid work UUID in product counts",
                instance,
            );
        };
        let Ok(count) = u64::try_from(row.product_count) else {
            return problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Invalid product count",
                instance,
            );
        };
        if seen_counts.insert(parsed.bytes) {
            work_counts.push(WorkProductCount {
                work_id: WorkIdBytes {
                    bytes: parsed.bytes,
                },
                product_count: count,
            });
        }
    }

    let mut popular: i64 = 0;
    let mut few_shot: i64 = 0;
    let mut exclude_from_training: i64 = 0;
    let mut works = Vec::with_capacity(snapshot.works.len());

    for row in snapshot.works {
        let Some(parsed) = parse_uuid(&row.work_id) else {
            return problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Invalid work UUID in works",
                instance,
            );
        };
        let wid = WorkIdBytes {
            bytes: parsed.bytes,
        };
        let resolved = resolve_work_bucket(Some(&wid), &manual_buckets, &work_counts);
        let (Some(bucket), Some(source)) = (resolved.bucket, resolved.source) else {
            return problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Unexpected unresolved bucket for existing work",
                instance,
            );
        };
        match bucket {
            EvaluationBucket::Popular => popular += row.completed_count,
            EvaluationBucket::FewShot => few_shot += row.completed_count,
            EvaluationBucket::ExcludeFromTraining => exclude_from_training += row.completed_count,
        }
        works.push(EvaluationWorkSummary {
            work_id: row.work_id,
            work_name: row.work_name,
            product_count: row.product_count,
            completed_count: row.completed_count,
            bucket: evaluation_bucket_name(bucket).to_owned(),
            bucket_source: bucket_source_name(source).to_owned(),
        });
    }

    let no_work = snapshot.no_work_completed_count;
    let completed_total = popular + few_shot + exclude_from_training + no_work;
    json_response(
        StatusCode::OK,
        &EvaluationSummaryResponse {
            completed_total,
            by_bucket: EvaluationByBucketCounts {
                popular,
                few_shot,
                exclude_from_training,
                no_work,
            },
            works,
        },
        instance,
    )
}

/// Sets or updates a manual evaluation bucket override for a work.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    put,
    path = "/evaluation/buckets/{work_id}",
    params(
        ("work_id" = String, Path, description = "Work UUID")
    ),
    request_body = SetEvaluationBucketRequest,
    responses(
        (status = 204, description = "Manual bucket override saved"),
        (status = 400, description = "Invalid input", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 404, description = "Work not found", body = ProblemDetails),
        (status = 415, description = "Content-Type must be application/json", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn set_evaluation_bucket(
    state: State<AdminAppState>,
    path: Path<String>,
    query: RawQuery,
    body: Bytes,
) -> Response {
    let instance = format!("/api/v1/admin/evaluation/buckets/{}", path.0);
    if let Err(detail) = parse_query_pairs(query.0.as_deref(), &[], &[]) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    let Some(work_id) = parse_uuid(&path.0) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid work_id UUID: {}", path.0),
            &instance,
        );
    };
    let req: SetEvaluationBucketRequest = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return problem_response(
                StatusCode::BAD_REQUEST,
                "Request body must be JSON object {\"bucket\": \"popular\"|\"few_shot\"|\"exclude_from_training\"}",
                &instance,
            );
        }
    };
    let Some(bucket) = parse_evaluation_bucket_name(&req.bucket) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid bucket: {}", req.bucket),
            &instance,
        );
    };

    match admin_store::set_evaluation_bucket(
        state.0.db.pool(),
        &work_id.canonical,
        evaluation_bucket_name(bucket),
        state.0.auth.user(),
    )
    .await
    {
        Ok(BucketMutationOutcome::Ok) => StatusCode::NO_CONTENT.into_response(),
        Ok(BucketMutationOutcome::WorkNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Work not found", &instance)
        }
        Err(error) => {
            tracing::error!(%error, work_id = %work_id.canonical, "Failed to set evaluation bucket");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save evaluation bucket override",
                &instance,
            )
        }
    }
}

/// Deletes a manual evaluation bucket override so the work returns to automatic resolution.
// TRUSTED: utoipa generates an OpenAPI description type next to the handler; verified code never uses it.
#[utoipa::path(
    delete,
    path = "/evaluation/buckets/{work_id}",
    params(
        ("work_id" = String, Path, description = "Work UUID")
    ),
    responses(
        (status = 204, description = "Manual bucket override removed"),
        (status = 400, description = "Invalid input", body = ProblemDetails),
        (status = 401, description = "Basic authentication required", body = ProblemDetails),
        (status = 404, description = "Work not found", body = ProblemDetails),
        (status = 500, description = "Internal error", body = ProblemDetails),
    )
)]
pub async fn delete_evaluation_bucket(
    state: State<AdminAppState>,
    path: Path<String>,
    query: RawQuery,
) -> Response {
    let instance = format!("/api/v1/admin/evaluation/buckets/{}", path.0);
    if let Err(detail) = parse_query_pairs(query.0.as_deref(), &[], &[]) {
        return problem_response(StatusCode::BAD_REQUEST, detail, &instance);
    }
    let Some(work_id) = parse_uuid(&path.0) else {
        return problem_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid work_id UUID: {}", path.0),
            &instance,
        );
    };

    match admin_store::delete_evaluation_bucket(state.0.db.pool(), &work_id.canonical).await {
        Ok(BucketMutationOutcome::Ok) => StatusCode::NO_CONTENT.into_response(),
        Ok(BucketMutationOutcome::WorkNotFound) => {
            problem_response(StatusCode::NOT_FOUND, "Work not found", &instance)
        }
        Err(error) => {
            tracing::error!(%error, work_id = %work_id.canonical, "Failed to delete evaluation bucket");
            problem_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete evaluation bucket override",
                &instance,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req_with_auth(value: &str) -> Request {
        Request::builder()
            .uri("/api/v1/admin/products")
            .header(header::AUTHORIZATION, value)
            .body(axum::body::Body::empty())
            .unwrap()
    }

    #[test]
    fn basic_auth_parsing_handles_case_colons_and_invalid_inputs() {
        let user = "reviewer";
        let pass = "pass:with:colons:1234567890";
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));

        assert!(verify_basic_auth_header(
            &req_with_auth(&format!("Basic {token}")),
            user,
            pass
        ));
        assert!(verify_basic_auth_header(
            &req_with_auth(&format!("bAsIc {token}")),
            user,
            pass
        ));
        assert!(!verify_basic_auth_header(
            &req_with_auth(&format!("Bearer {token}")),
            user,
            pass
        ));
        assert!(!verify_basic_auth_header(
            &req_with_auth("Basic not-valid-base64!!!"),
            user,
            pass
        ));
        assert!(!verify_basic_auth_header(
            &req_with_auth(&format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD.encode("no-colon-here")
            )),
            user,
            pass
        ));
        assert!(!verify_basic_auth_header(
            &req_with_auth(&format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD.encode(format!("{user}:wrong"))
            )),
            user,
            pass
        ));
    }

    #[test]
    fn content_type_validation_follows_rfc9110() {
        assert!(is_valid_json_content_type("application/json"));
        assert!(is_valid_json_content_type("APPLICATION/JSON"));
        assert!(is_valid_json_content_type(
            "application/json; charset=utf-8"
        ));
        assert!(is_valid_json_content_type(
            "Application/Json ; charset=\"utf-8\""
        ));
        assert!(is_valid_json_content_type(
            "application/json; example=\"a;b\"; charset=utf-8"
        ));
        assert!(!is_valid_json_content_type("text/plain"));
        assert!(!is_valid_json_content_type("application/json;"));
        assert!(!is_valid_json_content_type("application/json; invalid"));
        assert!(!is_valid_json_content_type("application / json"));
        assert!(!is_valid_json_content_type("application/problem+json"));
    }

    #[test]
    fn uuid_parser_accepts_canonical_and_rejects_malformed() {
        let parsed = parse_uuid("01937C00-1234-7000-8000-000000000001").unwrap();
        assert_eq!(parsed.canonical, "01937c00-1234-7000-8000-000000000001");
        assert_eq!(format_uuid_u128(parsed.value), parsed.canonical);
        assert!(parse_uuid("01937c00123470008000000000000001").is_none());
        assert!(parse_uuid("not-a-uuid").is_none());
    }

    #[test]
    fn query_parser_rejects_unknown_duplicate_and_empty_params() {
        assert!(parse_evaluation_records_query_runtime(None).is_ok());
        assert!(parse_evaluation_records_query_runtime(Some("limit=500&bucket=no_work")).is_ok());
        assert!(parse_evaluation_records_query_runtime(Some("limit=0")).is_err());
        assert!(parse_evaluation_records_query_runtime(Some("limit=501")).is_err());
        assert!(parse_evaluation_records_query_runtime(Some("limit=10&limit=20")).is_err());
        assert!(parse_evaluation_records_query_runtime(Some("unknown=1")).is_err());
        assert!(parse_evaluation_records_query_runtime(Some("bucket=")).is_err());
        assert!(parse_evaluation_records_query_runtime(Some("cursor=")).is_err());
    }
}
