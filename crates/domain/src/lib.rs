//! Pure logic. No I/O.

// Verified bodies spell out what these lints would shorten into std calls Verus has no spec for.
#![allow(
    clippy::manual_clamp,
    clippy::manual_range_contains,
    clippy::manual_unwrap_or
)]

pub mod candidate;
pub mod crawl;
pub mod detail;
pub mod health;
pub mod master;
pub mod paging;
pub mod review;
pub mod sale_status;

#[cfg(verus_only)]
mod verus_specs;
