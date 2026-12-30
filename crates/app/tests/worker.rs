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
