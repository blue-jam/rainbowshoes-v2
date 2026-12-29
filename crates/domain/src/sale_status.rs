//! Whether a shop still sells a product.

use vstd::prelude::*;

verus! {

/// The one vocabulary for a sales page's status.
#[derive(Clone, Copy)]
pub enum SaleStatus {
    /// 販売中
    OnSale,
    /// 予約受付中
    AcceptingReservations,
    /// 近日発売
    ComingSoon,
    /// 在庫切れ
    OutOfStock,
    /// 予約終了
    ReservationsClosed,
    /// 販売終了
    EndOfSale,
    /// 不明
    Unknown,
}

/// Which signs of a status were found on a sales page. Several can be present at once.
#[derive(Clone, Copy)]
pub struct SaleSignals {
    pub on_sale: bool,
    pub accepting_reservations: bool,
    pub coming_soon: bool,
    pub out_of_stock: bool,
    pub reservations_closed: bool,
    pub end_of_sale: bool,
}

/// STAT-1: 見つかった手がかりのうち、販売中、予約受付中、近日発売、在庫切れ、予約終了、販売終了の順で
/// 最初のものを状態にする。どれもなければ不明。
pub open spec fn the_first_sign_in_priority_order_decides(
    signals: SaleSignals,
    status: SaleStatus,
) -> bool {
    status == if signals.on_sale {
        SaleStatus::OnSale
    } else if signals.accepting_reservations {
        SaleStatus::AcceptingReservations
    } else if signals.coming_soon {
        SaleStatus::ComingSoon
    } else if signals.out_of_stock {
        SaleStatus::OutOfStock
    } else if signals.reservations_closed {
        SaleStatus::ReservationsClosed
    } else if signals.end_of_sale {
        SaleStatus::EndOfSale
    } else {
        SaleStatus::Unknown
    }
}

/// STAT-2: 既定の一覧に含めるのは販売中、予約受付中、近日発売、不明だけ。
/// 在庫切れ、予約終了、販売終了は含めない。
pub open spec fn only_on_sale_reserving_soon_and_unknown_are_listed(
    status: SaleStatus,
    listed: bool,
) -> bool {
    listed <==> (status is OnSale || status is AcceptingReservations || status is ComingSoon
        || status is Unknown)
}

pub fn determine_status(signals: SaleSignals) -> (status: SaleStatus)
    ensures
        the_first_sign_in_priority_order_decides(signals, status),
{
    if signals.on_sale {
        SaleStatus::OnSale
    } else if signals.accepting_reservations {
        SaleStatus::AcceptingReservations
    } else if signals.coming_soon {
        SaleStatus::ComingSoon
    } else if signals.out_of_stock {
        SaleStatus::OutOfStock
    } else if signals.reservations_closed {
        SaleStatus::ReservationsClosed
    } else if signals.end_of_sale {
        SaleStatus::EndOfSale
    } else {
        SaleStatus::Unknown
    }
}

/// Whether search and notifications include a page of this status unless asked otherwise.
pub fn is_listed_by_default(status: SaleStatus) -> (listed: bool)
    ensures
        only_on_sale_reserving_soon_and_unknown_are_listed(status, listed),
{
    match status {
        SaleStatus::OnSale
        | SaleStatus::AcceptingReservations
        | SaleStatus::ComingSoon
        | SaleStatus::Unknown => true,
        SaleStatus::OutOfStock | SaleStatus::ReservationsClosed | SaleStatus::EndOfSale => false,
    }
}

} // verus!

#[cfg(test)]
mod spots {
    use super::*;
    use vstd::pervasive::runtime_assert;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// pdd_spot: no sign means unknown, and each sign alone gives its own status.
    #[test]
    fn spot_individual_sale_signals() {
        let none = SaleSignals {
            on_sale: false,
            accepting_reservations: false,
            coming_soon: false,
            out_of_stock: false,
            reservations_closed: false,
            end_of_sale: false,
        };
        let unknown = determine_status(none);
        runtime_assert(matches!(unknown, SaleStatus::Unknown));
        let on_sale = determine_status(SaleSignals { on_sale: true, ..none });
        runtime_assert(matches!(on_sale, SaleStatus::OnSale));
        let accepting = determine_status(SaleSignals { accepting_reservations: true, ..none });
        runtime_assert(matches!(accepting, SaleStatus::AcceptingReservations));
        let soon = determine_status(SaleSignals { coming_soon: true, ..none });
        runtime_assert(matches!(soon, SaleStatus::ComingSoon));
        let out = determine_status(SaleSignals { out_of_stock: true, ..none });
        runtime_assert(matches!(out, SaleStatus::OutOfStock));
        let closed = determine_status(SaleSignals { reservations_closed: true, ..none });
        runtime_assert(matches!(closed, SaleStatus::ReservationsClosed));
        let ended = determine_status(SaleSignals { end_of_sale: true, ..none });
        runtime_assert(matches!(ended, SaleStatus::EndOfSale));
    }

    /// pdd_spot: each sign wins while every lower one is also present.
    #[test]
    fn spot_sale_signal_priority() {
        let all = SaleSignals {
            on_sale: true,
            accepting_reservations: true,
            coming_soon: true,
            out_of_stock: true,
            reservations_closed: true,
            end_of_sale: true,
        };
        let from_accepting = SaleSignals { on_sale: false, ..all };
        let from_soon = SaleSignals { accepting_reservations: false, ..from_accepting };
        let from_out = SaleSignals { coming_soon: false, ..from_soon };
        let from_closed = SaleSignals { out_of_stock: false, ..from_out };

        let first = determine_status(all);
        runtime_assert(matches!(first, SaleStatus::OnSale));
        let second = determine_status(from_accepting);
        runtime_assert(matches!(second, SaleStatus::AcceptingReservations));
        let third = determine_status(from_soon);
        runtime_assert(matches!(third, SaleStatus::ComingSoon));
        let fourth = determine_status(from_out);
        runtime_assert(matches!(fourth, SaleStatus::OutOfStock));
        let fifth = determine_status(from_closed);
        runtime_assert(matches!(fifth, SaleStatus::ReservationsClosed));
    }

    /// pdd_spot: the default listing answers for all seven statuses.
    #[test]
    fn spot_default_listing() {
        let on_sale = is_listed_by_default(SaleStatus::OnSale);
        runtime_assert(on_sale);
        let accepting = is_listed_by_default(SaleStatus::AcceptingReservations);
        runtime_assert(accepting);
        let soon = is_listed_by_default(SaleStatus::ComingSoon);
        runtime_assert(soon);
        let unknown = is_listed_by_default(SaleStatus::Unknown);
        runtime_assert(unknown);
        let out = is_listed_by_default(SaleStatus::OutOfStock);
        runtime_assert(!out);
        let closed = is_listed_by_default(SaleStatus::ReservationsClosed);
        runtime_assert(!closed);
        let ended = is_listed_by_default(SaleStatus::EndOfSale);
        runtime_assert(!ended);
    }

    /// pdd_refute: a sold-out sign does not override an on-sale sign.
    #[cfg(pdd_refute = "stock_overrides_active_sale")]
    #[test]
    fn refute_stock_overrides_active_sale() {
        let status = determine_status(SaleSignals {
            on_sale: true,
            accepting_reservations: false,
            coming_soon: false,
            out_of_stock: true,
            reservations_closed: false,
            end_of_sale: false,
        });
        runtime_assert(matches!(status, SaleStatus::OutOfStock));
    }

    /// pdd_refute: an unknown status stays in the default listing.
    #[cfg(pdd_refute = "default_excludes_unknown")]
    #[test]
    fn refute_default_excludes_unknown() {
        let listed = is_listed_by_default(SaleStatus::Unknown);
        runtime_assert(!listed);
    }

    /// pdd_refute: closed reservations are not in the default listing.
    #[cfg(pdd_refute = "default_includes_closed_reservations")]
    #[test]
    fn refute_default_includes_closed_reservations() {
        let listed = is_listed_by_default(SaleStatus::ReservationsClosed);
        runtime_assert(listed);
    }

    } // verus!
}
