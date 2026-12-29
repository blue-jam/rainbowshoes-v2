//! Pure logic. No I/O.

pub mod health;
pub mod master;
pub mod paging;
pub mod sale_status;

#[cfg(verus_only)]
mod verus_specs;
