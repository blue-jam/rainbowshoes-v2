//! Which rows one page of a list shows.

#[cfg(verus_only)]
use vstd::arithmetic::mul::lemma_mul_nonnegative;
use vstd::prelude::*;

verus! {

/// One page of a list, with every value already brought into range.
#[derive(Clone, Copy)]
pub struct PageWindow {
    /// The page number, counted from 0.
    pub page: i64,
    /// How many rows one page holds.
    pub per_page: i64,
    /// How many rows come before this page.
    pub offset: i64,
}

/// PAGE-1: 1ページの件数は、要求が 1 未満なら 1、100 を超えるなら 100、それ以外は要求のまま。
pub open spec fn per_page_is_limited_to_1_through_100(requested: i64, window: PageWindow) -> bool {
    window.per_page == if requested < 1 {
        1
    } else if requested > 100 {
        100
    } else {
        requested
    }
}

/// PAGE-1: ページ番号は、要求が負なら 0、それ以外は要求のまま。
pub open spec fn a_negative_page_becomes_page_0(requested: i64, window: PageWindow) -> bool {
    window.page == if requested < 0 {
        0
    } else {
        requested
    }
}

/// PAGE-1: offset は「ページ番号 × 件数」。64 ビット整数の最大値を超える場合は最大値にする。
pub open spec fn offset_counts_the_earlier_rows_without_overflow(window: PageWindow) -> bool {
    window.offset == if window.page * window.per_page > i64::MAX {
        i64::MAX as int
    } else {
        window.page * window.per_page
    }
}

/// Turns the numbers a caller asked for into a page that is safe to query. Any input is accepted.
pub fn page_window(page: i64, per_page: i64) -> (window: PageWindow)
    ensures
        per_page_is_limited_to_1_through_100(per_page, window),
        a_negative_page_becomes_page_0(page, window),
        offset_counts_the_earlier_rows_without_overflow(window),
{
    let per_page = if per_page < 1 {
        1
    } else if per_page > 100 {
        100
    } else {
        per_page
    };
    let page = if page < 0 {
        0
    } else {
        page
    };
    proof {
        lemma_mul_nonnegative(page as int, per_page as int);
    }
    let offset = match page.checked_mul(per_page) {
        Some(offset) => offset,
        None => i64::MAX,
    };
    PageWindow { page, per_page, offset }
}

} // verus!

#[cfg(test)]
mod spots {
    use super::*;
    use vstd::pervasive::runtime_assert;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// pdd_spot: page zero starts at offset zero and one row is a valid page size.
    #[test]
    fn spot_first_page() {
        let window = page_window(0, 1);
        runtime_assert(window.page == 0);
        runtime_assert(window.per_page == 1);
        runtime_assert(window.offset == 0);
    }

    /// pdd_spot: page one skips exactly one page and 100 rows is a valid page size.
    #[test]
    fn spot_second_page() {
        let window = page_window(1, 100);
        runtime_assert(window.page == 1);
        runtime_assert(window.per_page == 100);
        runtime_assert(window.offset == 100);
    }

    /// pdd_spot: a size of 101 becomes 100 before the offset is computed.
    #[test]
    fn spot_page_size_above_maximum() {
        let window = page_window(3, 101);
        runtime_assert(window.page == 3);
        runtime_assert(window.per_page == 100);
        runtime_assert(window.offset == 300);
    }

    /// pdd_spot: zero and negative sizes become one before the offset is computed.
    #[test]
    fn spot_nonpositive_page_sizes() {
        let zero = page_window(3, 0);
        runtime_assert(zero.page == 3);
        runtime_assert(zero.per_page == 1);
        runtime_assert(zero.offset == 3);

        let negative = page_window(3, -5);
        runtime_assert(negative.per_page == 1);
        runtime_assert(negative.offset == 3);
    }

    /// pdd_spot: negative page numbers become zero.
    #[test]
    fn spot_negative_page_numbers() {
        let negative = page_window(-1, 25);
        runtime_assert(negative.page == 0);
        runtime_assert(negative.per_page == 25);
        runtime_assert(negative.offset == 0);

        let minimum = page_window(i64::MIN, i64::MAX);
        runtime_assert(minimum.page == 0);
        runtime_assert(minimum.per_page == 100);
        runtime_assert(minimum.offset == 0);
    }

    /// pdd_spot: the largest page number is kept and the offset follows the size.
    #[test]
    fn spot_maximum_page_with_minimum_size() {
        let window = page_window(i64::MAX, i64::MIN);
        runtime_assert(window.page == i64::MAX);
        runtime_assert(window.per_page == 1);
        runtime_assert(window.offset == i64::MAX);
    }

    /// pdd_spot: the last representable offset is exact and the next page saturates.
    #[test]
    fn spot_offset_overflow_boundary() {
        let exact = page_window(92_233_720_368_547_758, 100);
        runtime_assert(exact.page == 92_233_720_368_547_758);
        runtime_assert(exact.offset == 9_223_372_036_854_775_800);

        let next = page_window(92_233_720_368_547_759, 100);
        runtime_assert(next.page == 92_233_720_368_547_759);
        // The solver needs the product spelled out.
        assert(92_233_720_368_547_759int * 100int == 9_223_372_036_854_775_900int) by (compute);
        runtime_assert(next.offset == i64::MAX);
    }

    /// pdd_refute: page one is not the first page.
    #[cfg(pdd_refute = "page_one_skips_nothing")]
    #[test]
    fn refute_page_one_skips_nothing() {
        let window = page_window(1, 25);
        runtime_assert(window.offset == 0);
    }

    /// pdd_refute: the offset never uses the size before it is limited.
    #[cfg(pdd_refute = "offset_uses_unlimited_size")]
    #[test]
    fn refute_offset_uses_unlimited_size() {
        let window = page_window(3, 101);
        runtime_assert(window.offset == 303);
    }

    /// pdd_refute: an overflowing offset does not restart at zero.
    #[cfg(pdd_refute = "overflow_resets_offset")]
    #[test]
    fn refute_overflow_resets_offset() {
        let window = page_window(i64::MAX, 100);
        runtime_assert(window.offset == 0);
    }

    /// pdd_refute: the first page whose offset overflows does not restart at zero.
    #[cfg(pdd_refute = "first_overflowing_page_resets_offset")]
    #[test]
    fn refute_first_overflowing_page_resets_offset() {
        let window = page_window(92_233_720_368_547_759, 100);
        runtime_assert(window.offset == 0);
    }

    } // verus!
}
