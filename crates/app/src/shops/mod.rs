//! Reading a shop's listings and storing what is on them. None of this is verified; the verified
//! job in `crawl.rs` reaches it only through its adapters.

pub mod amnibus;
pub mod client;
pub mod robots;
pub mod store;

use rainbowshoes_domain::crawl::SiteSign;
use vstd::prelude::*;

verus! {

/// Which listing to read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[verifier::external_derive]
pub enum Target {
    NewArrivals,
    /// One page of the listing of one work.
    Work {
        title_ids: String,
        title: String,
        page: u32,
    },
}

} // verus!

/// The listing of one work, as the new arrivals name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteWork {
    pub title_ids: String,
    pub title: String,
}

/// One product on a listing.
#[derive(Clone)]
pub struct Item {
    /// The shop's ID: digits, or empty when the listing gives none.
    pub id: String,
    pub name: String,
    pub sign: SiteSign,
    /// The forms of the work classification that may name a work.
    pub labels: Vec<String>,
    /// Tax included, in yen; the lowest when the listing shows several.
    pub price: Option<i32>,
    pub work: Option<SiteWork>,
}

/// Everything read from one page.
#[derive(Clone, Default)]
pub struct Listing {
    pub items: Vec<Item>,
    /// How many products all the pages hold, on the listing of a work.
    pub total: Option<u32>,
}
