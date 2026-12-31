//! How `worker` exits. The import itself is tested in tests/import.rs.

// The trust gate verifies every test target of a crate that has `pdd_spot` tests.
#[allow(unused_imports)]
use vstd::prelude::*;

use std::process::Command;

fn worker(arguments: &[&str]) -> bool {
    Command::new(env!("CARGO_BIN_EXE_worker"))
        .args(arguments)
        .env("DATABASE_URL", "postgres://nobody@127.0.0.1:1/nothing")
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn an_unknown_command_fails() {
    assert!(!worker(&["import-everything"]));
}

#[test]
fn import_masters_fails_without_a_database() {
    assert!(!worker(&["import-masters"]));
}

#[test]
fn retry_details_fails_without_a_database() {
    assert!(!worker(&["retry-details"]));
}

#[test]
fn generate_candidates_fails_without_a_database() {
    assert!(!worker(&["generate-candidates"]));
}

#[sqlx::test(migrations = "../../migrations")]
async fn retry_details_puts_the_given_up_products_back(pool: sqlx::PgPool) {
    sqlx::raw_sql(
        "WITH product AS (INSERT INTO products (name) VALUES ('缶バッジ') RETURNING id)
         INSERT INTO offers (product_id, site, site_product_id, url, status, detail_tries)
         SELECT id, 'amnibus', '1', 'https://example.invalid/1', 'on_sale', 5 FROM product",
    )
    .execute(&pool)
    .await
    .unwrap();
    let url = std::env::var("DATABASE_URL").unwrap();
    let (server, _) = url.rsplit_once('/').unwrap();
    let database = pool.connect_options().get_database().unwrap().to_owned();
    let status = Command::new(env!("CARGO_BIN_EXE_worker"))
        .arg("retry-details")
        .env("DATABASE_URL", format!("{server}/{database}"))
        .output()
        .unwrap()
        .status;
    assert!(status.success());
    let tries: i32 = sqlx::query_scalar("SELECT detail_tries FROM offers")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tries, 0);
}
