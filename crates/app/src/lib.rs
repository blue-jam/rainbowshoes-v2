//! Handlers, jobs and adapters to the outside world.

pub mod admin;
pub mod admin_api;
pub mod admin_highlights;
mod admin_store;
mod candidate_store;
pub mod candidates;
pub mod config;
pub mod crawl;
pub mod db;
pub mod detail;
pub mod health;
pub mod http;
pub mod import;
pub mod masters;
pub mod matching;
pub mod runtime;
pub mod schedule;
pub mod shops;

#[cfg(verus_only)]
mod verus_specs;
