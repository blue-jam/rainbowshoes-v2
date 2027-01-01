//! Admin review API and evaluation dataset integration tests against real PostgreSQL
//! (`docker compose up -d postgres`, `DATABASE_URL`).

// The trust gate verifies every test target of a crate that has `pdd_spot` tests.
#[allow(unused_imports)]
use vstd::prelude::*;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use base64::Engine;
use rainbowshoes_app::admin::AdminBasicAuth;
use rainbowshoes_app::config::ApiConfig;
use rainbowshoes_app::db::Db;
use rainbowshoes_app::http;
use rainbowshoes_domain::review::{
    BucketSource, EvaluationBucket, WorkIdBytes, resolve_work_bucket,
};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;

const TEST_USER: &str = "reviewer";
const TEST_PASS: &str = "test:admin-password-2027!";

fn test_auth() -> AdminBasicAuth {
    AdminBasicAuth::new(TEST_USER.to_owned(), TEST_PASS.to_owned())
}

fn basic_header(user: &str, pass: &str) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
    format!("Basic {encoded}")
}

fn valid_auth_header() -> String {
    basic_header(TEST_USER, TEST_PASS)
}

fn unreachable_db() -> Db {
    Db::connect_lazy("postgres://nobody@127.0.0.1:1/nothing").unwrap()
}

async fn send(
    router: axum::Router,
    req: Request<Body>,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    let response = router.oneshot(req).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "Response was not valid JSON (status {status}): {e}; body={}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, headers, body)
}

fn assert_problem_json(status: StatusCode, headers: &axum::http::HeaderMap, body: &Value) {
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/problem+json")
    );
    assert_eq!(body["type"], "about:blank");
    assert_eq!(body["status"], status.as_u16());
    assert!(body["title"].is_string());
    assert!(body["detail"].is_string());
    assert!(body["instance"].is_string());
}

async fn insert_work_with_id(pool: &PgPool, id: &str, name: &str) -> String {
    sqlx::query_scalar(
        "INSERT INTO works (id, wikidata_id, name, source_url)
         VALUES ($1::text::uuid, 'Q' || gen_random_uuid(), $2, 'https://example.invalid/')
         RETURNING id::text",
    )
    .bind(id)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn insert_work(pool: &PgPool, name: &str) -> String {
    sqlx::query_scalar(
        "INSERT INTO works (wikidata_id, name, source_url)
         VALUES ('Q' || gen_random_uuid(), $1, 'https://example.invalid/')
         RETURNING id::text",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn insert_character(pool: &PgPool, work_id: &str, name: &str) -> String {
    sqlx::query_scalar(
        "INSERT INTO characters (work_id, normalized_name, name, source_url)
         VALUES ($1::text::uuid, replace($2, ' ', ''), $2, 'https://example.invalid/')
         RETURNING id::text",
    )
    .bind(work_id)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn insert_group(pool: &PgPool, work_id: &str, name: &str) -> String {
    sqlx::query_scalar(
        "INSERT INTO character_groups (work_id, normalized_name, name, source_url)
         VALUES ($1::text::uuid, $2, $2, 'https://example.invalid/')
         RETURNING id::text",
    )
    .bind(work_id)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn insert_product(
    pool: &PgPool,
    work_id: Option<&str>,
    name: &str,
    detail_text: Option<&str>,
) -> String {
    let product_id: String = sqlx::query_scalar(
        "INSERT INTO products (name, work_id) VALUES ($1, $2::text::uuid) RETURNING id::text",
    )
    .bind(name)
    .bind(work_id)
    .fetch_one(pool)
    .await
    .unwrap();

    if let Some(detail) = detail_text {
        sqlx::query(
            "INSERT INTO offers (product_id, site, site_product_id, url, status, detail_text)
             VALUES ($1::text::uuid, 'amnibus', gen_random_uuid()::text, 'https://example.invalid/' || gen_random_uuid()::text, 'on_sale', $2)",
        )
        .bind(&product_id)
        .bind(detail)
        .execute(pool)
        .await
        .unwrap();
    }
    product_id
}

async fn insert_char_candidate(
    pool: &PgPool,
    product_id: &str,
    character_id: &str,
    term: &str,
    kind: &str,
    field: &str,
) {
    sqlx::query(
        "INSERT INTO product_characters (product_id, character_id, term, kind, field)
         VALUES ($1::text::uuid, $2::text::uuid, $3, $4, $5)",
    )
    .bind(product_id)
    .bind(character_id)
    .bind(term)
    .bind(kind)
    .bind(field)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_group_candidate(
    pool: &PgPool,
    product_id: &str,
    group_id: &str,
    term: &str,
    field: &str,
) {
    sqlx::query(
        "INSERT INTO product_groups (product_id, group_id, term, kind, field)
         VALUES ($1::text::uuid, $2::text::uuid, $3, 'group', $4)",
    )
    .bind(product_id)
    .bind(group_id)
    .bind(term)
    .bind(field)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
async fn unauthorized_products_returns_401_without_db_access(pool: PgPool) {
    // The router uses a fresh lazy pool. A query would open a connection to the test database.
    let router_pool = PgPoolOptions::new().connect_lazy_with((*pool.connect_options()).clone());
    let router = http::router(Db::from_pool(router_pool.clone()), test_auth());
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/admin/products")
        .header(
            header::AUTHORIZATION,
            basic_header(TEST_USER, "wrong-password-1234567890"),
        )
        .body(Body::empty())
        .unwrap();
    let (status, headers, body) = send(router, req).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        headers
            .get(header::WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok()),
        Some("Basic realm=\"admin\"")
    );
    assert_problem_json(status, &headers, &body);
    assert_eq!(router_pool.size(), 0);
}

#[tokio::test]
async fn unauthorized_write_returns_401_before_content_type_and_db() {
    let router = http::router(unreachable_db(), test_auth());
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/admin/products/not-a-uuid/complete")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("not json"))
        .unwrap();
    let (status, headers, body) = send(router, req).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        headers
            .get(header::WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok()),
        Some("Basic realm=\"admin\"")
    );
    assert_problem_json(status, &headers, &body);
}

#[test]
fn invalid_admin_basic_env_prevents_startup() {
    let make_lookup = |vars: &'static [(&'static str, &'static str)]| {
        move |key: &str| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_owned())
        }
    };
    assert!(ApiConfig::from_lookup(make_lookup(&[("DATABASE_URL", "postgres://x")])).is_err());
    assert!(
        ApiConfig::from_lookup(make_lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("ADMIN_BASIC_USER", "bad:user"),
            ("ADMIN_BASIC_PASSWORD", "12345678901234567890"),
        ]))
        .is_err()
    );
    assert!(
        ApiConfig::from_lookup(make_lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("ADMIN_BASIC_USER", "reviewer"),
            ("ADMIN_BASIC_PASSWORD", "1234567890123456789"),
        ]))
        .is_err()
    );
    assert!(
        ApiConfig::from_lookup(make_lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("ADMIN_BASIC_USER", "reviewer"),
            ("ADMIN_BASIC_PASSWORD", "pass:with:colon:12345"),
        ]))
        .is_ok()
    );
}

#[tokio::test]
async fn unsupported_admin_method_returns_problem_details() {
    let request = Request::builder()
        .method(Method::PATCH)
        .uri("/api/v1/admin/products")
        .header(header::AUTHORIZATION, valid_auth_header())
        .body(Body::empty())
        .unwrap();
    let (status, headers, body) = send(http::router(unreachable_db(), test_auth()), request).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(headers[header::ALLOW].to_str().unwrap().contains("GET"));
    assert_problem_json(status, &headers, &body);
}

#[sqlx::test(migrations = "../../migrations")]
async fn authorized_products_returns_200(pool: PgPool) {
    let w = insert_work(&pool, "テスト作品").await;
    let c = insert_character(&pool, &w, "星乃咲良").await;
    let p = insert_product(
        &pool,
        Some(&w),
        "星乃咲良 アクリルスタンド",
        Some("詳細本文"),
    )
    .await;
    insert_char_candidate(&pool, &p, &c, "星乃咲良", "full_name", "product_name").await;

    // Case-insensitive Basic scheme + password containing ':'
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(format!("{TEST_USER}:{TEST_PASS}"));
    let router = http::router(Db::from_pool(pool), test_auth());
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/admin/products?status=pending&limit=10")
        .header(header::AUTHORIZATION, format!("bAsIc {encoded}"))
        .body(Body::empty())
        .unwrap();
    let (status, _, body) = send(router, req).await;
    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["product_id"], p);
    assert_eq!(items[0]["review_status"], "pending");
    assert_eq!(items[0]["candidate_count"], 1);
    assert_eq!(items[0]["unjudged_count"], 1);
    assert!(body["next_cursor"].is_null());
}

#[sqlx::test(migrations = "../../migrations")]
async fn error_precedence_and_rfc9457_format(pool: PgPool) {
    let db = Db::from_pool(pool);

    // 415 beats 400 (bad UUID + invalid JSON + wrong Content-Type)
    let (status, headers, body) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/admin/products/not-a-uuid/complete")
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from("not json"))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_problem_json(status, &headers, &body);

    // Valid Content-Type with charset parameter passes 415 and reaches 400 on unknown JSON field
    let (status, headers, body) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/admin/products/01937c00-1234-7000-8000-000000000001/complete")
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "Application/Json; charset=utf-8")
            .body(Body::from(r#"{"unexpected": true}"#))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_problem_json(status, &headers, &body);

    // Unknown / duplicate / empty query params return 400 (never 422 or text/plain)
    for uri in [
        "/api/v1/admin/products?unknown=1",
        "/api/v1/admin/products?limit=10&limit=20",
        "/api/v1/admin/products?status=",
        "/api/v1/admin/products?limit=101",
        "/api/v1/admin/evaluation/summary?foo=bar",
        "/api/v1/admin/evaluation/records?limit=501",
    ] {
        let (status, headers, body) = send(
            http::router(db.clone(), test_auth()),
            Request::builder()
                .method(Method::GET)
                .uri(uri)
                .header(header::AUTHORIZATION, valid_auth_header())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "uri={uri}");
        assert_problem_json(status, &headers, &body);
    }

    // 404 on unknown product UUID
    let (status, headers, body) = send(
        http::router(db, test_auth()),
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/admin/products/01937c00-1234-7000-8000-000000000099")
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_problem_json(status, &headers, &body);
}

#[sqlx::test(migrations = "../../migrations")]
async fn review_state_transitions_enforce_409_conflicts(pool: PgPool) {
    let w = insert_work(&pool, "作品A").await;
    let c1 = insert_character(&pool, &w, "キャラ1").await;
    let c2 = insert_character(&pool, &w, "キャラ2").await;
    let g1 = insert_group(&pool, &w, "ユニット1").await;
    let p = insert_product(&pool, Some(&w), "商品P", Some("キャラ1 ユニット1")).await;
    insert_char_candidate(&pool, &p, &c1, "キャラ1", "full_name", "detail").await;
    insert_group_candidate(&pool, &p, &g1, "ユニット1", "detail").await;

    let db = Db::from_pool(pool.clone());

    // Complete with unjudged candidates -> 409
    let (status, headers, body) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/complete"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_problem_json(status, &headers, &body);

    // Approve character only, group still unjudged -> complete still 409
    let (status, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!(
                "/api/v1/admin/products/{p}/candidates/{c1}/approve"
            ))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/complete"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Reject group -> complete succeeds (204)
    let (status, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/candidates/{g1}/reject"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/complete"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (completed_at_1, completed_by_1): (String, String) = sqlx::query_as(
        "SELECT completed_at::text, completed_by FROM product_reviews WHERE product_id = $1::text::uuid",
    )
    .bind(&p)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(completed_by_1, TEST_USER);

    // Second complete is idempotent 204 and does NOT overwrite completed_at or completed_by
    let (status, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/complete"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (completed_at_2, completed_by_2): (String, String) = sqlx::query_as(
        "SELECT completed_at::text, completed_by FROM product_reviews WHERE product_id = $1::text::uuid",
    )
    .bind(&p)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(completed_at_1, completed_at_2);
    assert_eq!(completed_by_1, completed_by_2);

    // Mutations on completed product return 409 (approve same value, reject, manual add)
    for (uri, payload) in [
        (
            format!("/api/v1/admin/products/{p}/candidates/{c1}/approve"),
            "{}",
        ),
        (
            format!("/api/v1/admin/products/{p}/candidates/{c1}/reject"),
            "{}",
        ),
        (
            format!("/api/v1/admin/products/{p}/characters"),
            &json!({"character_id": c2}).to_string(),
        ),
    ] {
        let (status, headers, body) = send(
            http::router(db.clone(), test_auth()),
            Request::builder()
                .method(Method::POST)
                .uri(&uri)
                .header(header::AUTHORIZATION, valid_auth_header())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_owned()))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "uri={uri}");
        assert_problem_json(status, &headers, &body);
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn pending_review_allows_misclick_correction_until_completed(pool: PgPool) {
    let w = insert_work(&pool, "作品B").await;
    let c1 = insert_character(&pool, &w, "キャラ1").await;
    let c2 = insert_character(&pool, &w, "キャラ2").await;
    let p = insert_product(&pool, Some(&w), "商品P", Some("キャラ1")).await;
    insert_char_candidate(&pool, &p, &c1, "キャラ1", "full_name", "detail").await;

    let db = Db::from_pool(pool);

    // Approve then switch to reject while pending -> both 204
    let (s1, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!(
                "/api/v1/admin/products/{p}/candidates/{c1}/approve"
            ))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s1, StatusCode::NO_CONTENT);

    let (s2, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/candidates/{c1}/reject"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s2, StatusCode::NO_CONTENT);

    // Deleting an automatic candidate (added_manually = false) -> 409
    let (s_del_auto, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/v1/admin/products/{p}/characters/{c1}"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s_del_auto, StatusCode::CONFLICT);

    // Add manual character c2 -> 201
    let (s_add, _, added) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/characters"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({"character_id": c2}).to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s_add, StatusCode::CREATED);
    assert_eq!(added["subject"], c2);
    assert_eq!(added["added_manually"], true);
    assert_eq!(added["judgement"], "approved");
    assert_eq!(added["kind"], "full_name");
    assert_eq!(added["field"], "detail");

    // Rejecting manual character -> 409
    let (s_rej_manual, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/candidates/{c2}/reject"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s_rej_manual, StatusCode::CONFLICT);

    // Delete manual character without Content-Type -> 204
    let (s_del, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/v1/admin/products/{p}/characters/{c2}"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s_del, StatusCode::NO_CONTENT);

    // Re-add c2, complete product, then DELETE c2 returns 409
    let (s_readd, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/characters"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({"character_id": c2}).to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(s_readd, StatusCode::CREATED);

    let (s_comp, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/complete"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s_comp, StatusCode::NO_CONTENT);

    let (s_del_done, _, _) = send(
        http::router(db, test_auth()),
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/v1/admin/products/{p}/characters/{c2}"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s_del_done, StatusCode::CONFLICT);
}

#[sqlx::test(migrations = "../../migrations")]
async fn duplicate_manual_character_add_returns_409(pool: PgPool) {
    let w = insert_work(&pool, "作品C").await;
    let c1 = insert_character(&pool, &w, "キャラ1").await;
    let p = insert_product(&pool, Some(&w), "商品P", None).await;
    insert_char_candidate(&pool, &p, &c1, "キャラ1", "full_name", "product_name").await;

    let (status, headers, body) = send(
        http::router(Db::from_pool(pool), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/characters"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({"character_id": c1}).to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_problem_json(status, &headers, &body);
}

#[sqlx::test(migrations = "../../migrations")]
async fn product_detail_utf16_highlights_and_multi_work_character_search(pool: PgPool) {
    let w1 = insert_work(&pool, "作品1").await;
    let w2 = insert_work(&pool, "作品2").await;
    let c1 = insert_character(&pool, &w1, "100%_星乃咲良").await;
    sqlx::query("INSERT INTO character_works (character_id, work_id) VALUES ($1::text::uuid, $2::text::uuid)")
        .bind(&c1)
        .bind(&w2)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO character_aliases (character_id, name) VALUES ($1::text::uuid, 'さくら'), ($1::text::uuid, 'アリス')")
        .bind(&c1)
        .execute(&pool)
        .await
        .unwrap();

    let p = insert_product(
        &pool,
        Some(&w1),
        "😀さくらバッジ",
        Some("✨Alice特製グッズ"),
    )
    .await;
    insert_char_candidate(&pool, &p, &c1, "さくら", "alias", "product_name").await;

    let db = Db::from_pool(pool.clone());

    // Product detail + UTF-16 highlights (emoji takes 2 UTF-16 units -> さくら starts at 2, ends at 5)
    let (status, _, detail) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::GET)
            .uri(format!("/api/v1/admin/products/{p}"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["highlights"][0]["field"], "product_name");
    assert_eq!(detail["highlights"][0]["start"], 2);
    assert_eq!(detail["highlights"][0]["end"], 5);
    assert_eq!(detail["highlights"][0]["term"], "さくら");

    // Search characters with LIKE wildcard escaping & multi-work deduplication
    let (status, _, search) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::GET)
            .uri(format!(
                "/api/v1/admin/characters?query=100%25_&work_id={w2}"
            ))
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = search["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["character_id"], c1);
    assert_eq!(items[0]["works"].as_array().unwrap().len(), 2);
    let aliases: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM character_aliases WHERE character_id = $1::text::uuid ORDER BY name",
    )
    .bind(&c1)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(aliases.len(), 2);
    assert_eq!(items[0]["aliases"], json!(aliases));

    // Empty / whitespace query is treated as unset
    let (status, _, search_empty) = send(
        http::router(db, test_auth()),
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/admin/characters?query=%20%20")
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(search_empty["items"].as_array().unwrap().len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn evaluation_records_match_completed_selection_and_summary(pool: PgPool) {
    // Work with FNV-1a % 100 == 19 -> auto exclude_from_training (last byte 30 = 0x1e)
    let w_excl =
        insert_work_with_id(&pool, "00000000-0000-0000-0000-00000000001e", "除外作品").await;
    // Work with FNV-1a % 100 == 20 -> non-excluded (last byte 23 = 0x17) -> popular if >= 20 products
    let w_pop =
        insert_work_with_id(&pool, "00000000-0000-0000-0000-000000000017", "人気作品").await;
    // Work with FNV-1a % 100 == 21 -> non-excluded (last byte 0 = 0x00) -> few_shot (< 20 products)
    let w_few =
        insert_work_with_id(&pool, "00000000-0000-0000-0000-000000000000", "少数作品").await;

    // Sanity check against domain resolver
    assert_eq!(
        resolve_work_bucket(
            Some(&WorkIdBytes {
                bytes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 30]
            }),
            &vec![],
            &vec![]
        )
        .bucket,
        Some(EvaluationBucket::ExcludeFromTraining)
    );

    let c_pop = insert_character(&pool, &w_pop, "人気キャラ").await;
    let c_manual = insert_character(&pool, &w_pop, "手動キャラ").await;
    let c_unjudged_later = insert_character(&pool, &w_pop, "後発未判定キャラ").await;

    // 20 products in w_pop so it automatically qualifies as popular
    let p_pop = insert_product(&pool, Some(&w_pop), "人気商品1", Some("本文1")).await;
    for i in 2..=20 {
        insert_product(&pool, Some(&w_pop), &format!("人気商品{i}"), None).await;
    }
    let p_pending = insert_product(&pool, Some(&w_few), "未完了商品", None).await;
    let p_excl = insert_product(&pool, Some(&w_excl), "除外作品商品", None).await;
    let p_few = insert_product(&pool, Some(&w_few), "少数作品商品", None).await;
    let p_no_work = insert_product(&pool, None, "作品なし商品", None).await;

    insert_char_candidate(&pool, &p_pop, &c_pop, "人気キャラ", "full_name", "detail").await;

    let db = Db::from_pool(pool.clone());

    // Judge c_pop, add c_manual, and complete p_pop, p_excl, p_few, p_no_work (leaving p_pending pending)
    send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!(
                "/api/v1/admin/products/{p_pop}/candidates/{c_pop}/approve"
            ))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p_pop}/characters"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({"character_id": c_manual}).to_string()))
            .unwrap(),
    )
    .await;

    for pid in [&p_pop, &p_excl, &p_few, &p_no_work] {
        let (st, _, _) = send(
            http::router(db.clone(), test_auth()),
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/v1/admin/products/{pid}/complete"))
                .header(header::AUTHORIZATION, valid_auth_header())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::NO_CONTENT);
    }

    // Simulate a worker adding a new unjudged candidate after completion: must NOT appear in records!
    insert_char_candidate(
        &pool,
        &p_pop,
        &c_unjudged_later,
        "後発未判定キャラ",
        "full_name",
        "detail",
    )
    .await;

    let (status, _, records) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/admin/evaluation/records?limit=500")
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = records["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    assert!(records["next_cursor"].is_null());

    let find = |pid: &str| items.iter().find(|it| it["product_id"] == pid).unwrap();
    assert!(items.iter().all(|it| it["product_id"] != p_pending));
    assert_eq!(find(&p_pop)["bucket"], "popular");
    assert_eq!(find(&p_pop)["bucket_source"], "auto");
    assert_eq!(find(&p_excl)["bucket"], "exclude_from_training");
    assert_eq!(find(&p_few)["bucket"], "few_shot");
    assert!(find(&p_no_work)["bucket"].is_null());
    assert!(find(&p_no_work)["bucket_source"].is_null());

    // approved_character_ids contains both c_pop and c_manual, excludes c_unjudged_later
    let approved = find(&p_pop)["approved_character_ids"].as_array().unwrap();
    assert_eq!(approved.len(), 2);
    assert!(approved.iter().all(|id| id != &c_unjudged_later));
    assert_eq!(
        find(&p_pop)["manually_added_character_ids"],
        json!([c_manual])
    );

    // Summary agrees with records
    let (status, _, summary) = send(
        http::router(db, test_auth()),
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/admin/evaluation/summary")
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(summary["completed_total"], 4);
    assert_eq!(summary["by_bucket"]["popular"], 1);
    assert_eq!(summary["by_bucket"]["few_shot"], 1);
    assert_eq!(summary["by_bucket"]["exclude_from_training"], 1);
    assert_eq!(summary["by_bucket"]["no_work"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn manual_bucket_override_takes_precedence_over_auto_rule(pool: PgPool) {
    // Automatically few_shot (hash % 100 == 21, product count == 1 < 20)
    let w = insert_work_with_id(
        &pool,
        "00000000-0000-0000-0000-000000000000",
        "上書き対象作品",
    )
    .await;
    let p = insert_product(&pool, Some(&w), "商品W", None).await;
    let db = Db::from_pool(pool);

    let (st, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/admin/products/{p}/complete"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // Override to popular
    let (st, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::PUT)
            .uri(format!("/api/v1/admin/evaluation/buckets/{w}"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"bucket":"popular"}"#))
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _, body) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/admin/evaluation/records?bucket=popular")
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["items"][0]["bucket"], "popular");
    assert_eq!(body["items"][0]["bucket_source"], "manual");

    // Delete override -> returns to auto few_shot
    let (st, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/v1/admin/evaluation/buckets/{w}"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // Idempotent second DELETE -> still 204
    let (st, _, _) = send(
        http::router(db.clone(), test_auth()),
        Request::builder()
            .method(Method::DELETE)
            .uri(format!("/api/v1/admin/evaluation/buckets/{w}"))
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _, body) = send(
        http::router(db, test_auth()),
        Request::builder()
            .method(Method::GET)
            .uri("/api/v1/admin/evaluation/records?bucket=few_shot")
            .header(header::AUTHORIZATION, valid_auth_header())
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["items"][0]["bucket"], "few_shot");
    assert_eq!(body["items"][0]["bucket_source"], "auto");
    assert_eq!(BucketSource::Auto, BucketSource::Auto);
}

#[sqlx::test(migrations = "../../migrations")]
async fn evaluation_records_cursor_paging_has_no_gaps_or_duplicates(pool: PgPool) {
    let db = Db::from_pool(pool.clone());
    let mut created_ids = Vec::new();
    for i in 0..5 {
        let p = insert_product(&pool, None, &format!("完了商品{i}"), None).await;
        let (st, _, _) = send(
            http::router(db.clone(), test_auth()),
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/v1/admin/products/{p}/complete"))
                .header(header::AUTHORIZATION, valid_auth_header())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::NO_CONTENT);
        created_ids.push(p);
    }
    created_ids.sort();

    let mut collected = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let uri = match &cursor {
            None => "/api/v1/admin/evaluation/records?limit=2".to_owned(),
            Some(c) => format!("/api/v1/admin/evaluation/records?limit=2&cursor={c}"),
        };
        let (st, _, body) = send(
            http::router(db.clone(), test_auth()),
            Request::builder()
                .method(Method::GET)
                .uri(&uri)
                .header(header::AUTHORIZATION, valid_auth_header())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        pages += 1;
        for item in body["items"].as_array().unwrap() {
            collected.push(item["product_id"].as_str().unwrap().to_owned());
        }
        cursor = body["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(pages, 3);
    assert_eq!(collected, created_ids);
}

#[sqlx::test(migrations = "../../migrations")]
async fn db_constraints_enforce_three_valued_logic(pool: PgPool) {
    let w = insert_work(&pool, "制約テスト作品").await;
    let c = insert_character(&pool, &w, "制約キャラ").await;
    let p = insert_product(&pool, Some(&w), "制約商品", None).await;

    // added_manually = true with judgement = NULL must fail CHECK constraint!
    let res_null = sqlx::query(
        "INSERT INTO product_characters (product_id, character_id, term, kind, field, judgement, judged_at, added_manually)
         VALUES ($1::text::uuid, $2::text::uuid, '制約キャラ', 'full_name', 'detail', NULL, NULL, true)",
    )
    .bind(&p)
    .bind(&c)
    .execute(&pool)
    .await;
    assert!(res_null.is_err());

    // added_manually = true with judgement = 'rejected' must fail CHECK constraint!
    let res_rej = sqlx::query(
        "INSERT INTO product_characters (product_id, character_id, term, kind, field, judgement, judged_at, added_manually)
         VALUES ($1::text::uuid, $2::text::uuid, '制約キャラ', 'full_name', 'detail', 'rejected', now(), true)",
    )
    .bind(&p)
    .bind(&c)
    .execute(&pool)
    .await;
    assert!(res_rej.is_err());

    // product_reviews completed without completed_by must fail CHECK constraint!
    let res_rev = sqlx::query(
        "INSERT INTO product_reviews (product_id, status, completed_at, completed_by)
         VALUES ($1::text::uuid, 'completed', now(), NULL)",
    )
    .bind(&p)
    .execute(&pool)
    .await;
    assert!(res_rev.is_err());
}
