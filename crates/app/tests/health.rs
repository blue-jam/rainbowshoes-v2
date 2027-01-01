//! Needs a PostgreSQL at DATABASE_URL (`docker compose up -d postgres`).

// The trust gate verifies every test target of a crate that has `pdd_spot` tests.
#[allow(unused_imports)]
use vstd::prelude::*;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use rainbowshoes_app::admin::AdminBasicAuth;
use rainbowshoes_app::db::Db;
use rainbowshoes_app::http;
use tower::ServiceExt;

async fn status(db: Db, path: &str) -> StatusCode {
    let request = Request::get(path).body(Body::empty()).unwrap();
    let auth = AdminBasicAuth::new("reviewer".to_owned(), "0123456789abcdefghij".to_owned());
    http::router(db, auth)
        .oneshot(request)
        .await
        .unwrap()
        .status()
}

fn unreachable_db() -> Db {
    Db::connect_lazy("postgres://nobody@127.0.0.1:1/nothing").unwrap()
}

#[tokio::test]
async fn healthz_answers_without_a_database() {
    assert_eq!(
        status(unreachable_db(), "/api/healthz").await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn readyz_reports_an_unreachable_database() {
    assert_eq!(
        status(unreachable_db(), "/api/readyz").await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn readyz_is_ok_with_a_migrated_database() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required by this test");
    let db = Db::connect_lazy(&url).unwrap();
    db.migrate().await.unwrap();
    assert_eq!(status(db, "/api/readyz").await, StatusCode::OK);
}
