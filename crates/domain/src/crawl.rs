//! What a crawl of a shop reads from a listed product.

// The planned signatures take `&Vec`, as the rest of the verified code does.
#![allow(clippy::ptr_arg)]

use vstd::prelude::*;

// Only specs and tests name `Change` and `MasterKey`, and `cargo build` erases those.
#[allow(unused_imports)]
use crate::master::{Change, MasterKey, Record};
#[cfg(verus_only)]
use crate::master::{changes_follow_the_import_rules, is_writable, texts};
#[cfg(verus_only)]
use crate::sale_status::the_first_sign_in_priority_order_decides;
use crate::sale_status::{SaleSignals, SaleStatus, determine_status};

verus! {

/// How one listing states a product's status. The new-arrivals page gives a code and a flag; the
/// pages of one work give only the words on the card.
#[verifier::external_derive]
#[derive(Clone)]
pub enum SiteSign {
    Code { code: String, discontinued: bool },
    Label { label: String },
}

/// One listed product as read from a page.
#[verifier::external_derive]
#[derive(Clone)]
pub struct Listed {
    /// The key is the site (scope) and the site's product ID; the name is the product's.
    pub record: Record,
    pub sign: SiteSign,
    /// The forms of the site's work classification that may name a work.
    pub labels: Vec<String>,
}

/// The signals an AMNIBUS status code and its discontinued flag carry.
pub open spec fn amnibus_code_signals(code: Seq<char>, discontinued: bool) -> SaleSignals {
    SaleSignals {
        on_sale: code == "IN_STOCK"@,
        accepting_reservations: code == "PRE_ORDER"@,
        coming_soon: code == "PRE_RESERVATION"@,
        out_of_stock: code == "SOLD_OUT"@,
        reservations_closed: code == "RESERVATION_CLOSED"@,
        end_of_sale: discontinued,
    }
}

/// The signals the words on an AMNIBUS card carry.
pub open spec fn amnibus_label_signals(label: Seq<char>) -> SaleSignals {
    SaleSignals {
        on_sale: label == "在庫あり"@ || label == "残りわずか"@,
        accepting_reservations: label == "予約受付中"@ || label == "二次受注中"@ || label
            == "数量限定"@,
        coming_soon: label == "まもなく予約開始"@ || label == "まもなく販売開始"@,
        out_of_stock: label == "在庫切れ"@,
        reservations_closed: label == "予約終了"@,
        end_of_sale: false,
    }
}

/// STAT-3: サイトの状態のコードか表記から決まる手がかりを、STAT-1 の順で状態にする。
/// 知らないコードや表記は手がかりにしない。
pub open spec fn the_site_sign_decides_the_status(sign: SiteSign, status: SaleStatus) -> bool {
    the_first_sign_in_priority_order_decides(
        match sign {
            SiteSign::Code { code, discontinued } => amnibus_code_signals(code@, discontinued),
            SiteSign::Label { label } => amnibus_label_signals(label@),
        },
        status,
    )
}

/// The work `id` has a name or nickname equal to one of the non-empty labels.
pub open spec fn a_label_names_the_work(
    labels: Seq<String>,
    names: Seq<Record>,
    id: Seq<char>,
) -> bool {
    exists|n: int, l: int|
        #![trigger names[n], labels[l]]
        0 <= n < names.len() && 0 <= l < labels.len() && names[n].key.id@ == id && labels[l]@
            == names[n].name@ && labels[l]@.len() > 0
}

/// Exactly one work is named by the labels, and it is `id`.
pub open spec fn is_the_only_named_work(
    labels: Seq<String>,
    names: Seq<Record>,
    id: Seq<char>,
) -> bool {
    &&& a_label_names_the_work(labels, names, id)
    &&& forall|other: Seq<char>| #[trigger]
        a_label_names_the_work(labels, names, other) ==> other == id
}

/// WORK-1: 呼び名と名前か別名が一致する作品がちょうど1つなら、その作品を付ける。
/// 0件か2件以上なら付けない。
pub open spec fn the_only_matching_work_is_chosen(
    labels: Seq<String>,
    names: Seq<Record>,
    chosen: Option<String>,
) -> bool {
    match chosen {
        Some(id) => is_the_only_named_work(labels, names, id@),
        None => forall|id: Seq<char>| !#[trigger] is_the_only_named_work(labels, names, id),
    }
}

/// The scope every offer of AMNIBUS has.
pub open spec fn amnibus_scopes() -> Seq<Seq<char>> {
    seq!["amnibus"@]
}

/// ING-1: 販売ページは、商品 ID ごとに、ある行は更新し、ない ID だけ追加する。削除しない。
/// 名前が 1〜200 文字で ID が空でない商品だけを書き込む。
pub open spec fn offers_follow_the_ingest_rules(
    existing: Seq<MasterKey>,
    items: Seq<Listed>,
    changes: Seq<Change>,
) -> bool {
    changes_follow_the_import_rules(existing, records_of(items), amnibus_scopes(), changes)
}

/// The records of the listed products, in order.
pub open spec fn records_of(items: Seq<Listed>) -> Seq<Record> {
    items.map_values(|item: Listed| item.record)
}

/// At least one listed product can be saved.
pub open spec fn some_item_is_writable(items: Seq<Listed>) -> bool {
    exists|i: int|
        0 <= i < items.len() && is_writable((#[trigger] items[i]).record, amnibus_scopes())
}

/// The scope list is AMNIBUS alone.
pub open spec fn is_the_amnibus_scope_alone(scopes: Seq<String>) -> bool {
    texts(scopes) == amnibus_scopes()
}

pub fn status_of_sign(sign: &SiteSign) -> (status: SaleStatus)
    ensures
        // サイトの状態のコードか表記から決まる手がかりを、STAT-1 の順で状態にし、知らないコードや表記は手がかりにしない
        the_site_sign_decides_the_status(*sign, status),
{
    let signals = match sign {
        SiteSign::Code { code, discontinued } => {
            let code = code.as_str();
            SaleSignals {
                on_sale: code == "IN_STOCK",
                accepting_reservations: code == "PRE_ORDER",
                coming_soon: code == "PRE_RESERVATION",
                out_of_stock: code == "SOLD_OUT",
                reservations_closed: code == "RESERVATION_CLOSED",
                end_of_sale: *discontinued,
            }
        },
        SiteSign::Label { label } => {
            let label = label.as_str();
            SaleSignals {
                on_sale: label == "在庫あり" || label == "残りわずか",
                accepting_reservations: label == "予約受付中" || label == "二次受注中" || label
                    == "数量限定",
                coming_soon: label == "まもなく予約開始" || label == "まもなく販売開始",
                out_of_stock: label == "在庫切れ",
                reservations_closed: label == "予約終了",
                end_of_sale: false,
            }
        },
    };
    determine_status(signals)
}

/// One of the non-empty labels is this name.
spec fn some_label_is(labels: Seq<String>, name: Seq<char>) -> bool {
    exists|l: int| 0 <= l < labels.len() && (#[trigger] labels[l])@ == name && labels[l]@.len() > 0
}

fn is_among_the_labels(labels: &Vec<String>, name: &String) -> (found: bool)
    ensures
        found == some_label_is(labels@, name@),
{
    if name.as_str().is_empty() {
        return false;
    }
    let mut l: usize = 0;
    while l < labels.len()
        invariant
            l <= labels.len(),
            name@.len() > 0,
            forall|k: int| 0 <= k < l ==> (#[trigger] labels@[k])@ != name@,
        decreases labels.len() - l,
    {
        if labels[l] == *name {
            return true;
        }
        l += 1;
    }
    false
}

/// The labels name a work exactly when one of its records has a name among them.
proof fn lemma_a_record_names_its_work(labels: Seq<String>, names: Seq<Record>, n: int)
    requires
        0 <= n < names.len(),
        some_label_is(labels, names[n].name@),
    ensures
        a_label_names_the_work(labels, names, names[n].key.id@),
{
    let l = choose|l: int|
        0 <= l < labels.len() && (#[trigger] labels[l])@ == names[n].name@ && labels[l]@.len() > 0;
    assert(names[n].key.id@ == names[n].key.id@ && labels[l]@ == names[n].name@);
}

pub fn choose_work(labels: &Vec<String>, names: &Vec<Record>) -> (chosen: Option<String>)
    ensures
        // 呼び名と名前か別名が一致する作品がちょうど1つならその作品を付け、0件か2件以上なら付けない
        the_only_matching_work_is_chosen(labels@, names@, chosen),
{
    // The position of the first record the labels name.
    let mut first: Option<usize> = None;
    let mut n: usize = 0;
    while n < names.len()
        invariant
            n <= names.len(),
            match first {
                Some(f) => {
                    &&& f < n
                    &&& some_label_is(labels@, names@[f as int].name@)
                    &&& forall|k: int|
                        0 <= k < n && some_label_is(labels@, (#[trigger] names@[k]).name@)
                            ==> names@[k].key.id@ == names@[f as int].key.id@
                },
                None => forall|k: int|
                    0 <= k < n ==> !some_label_is(labels@, (#[trigger] names@[k]).name@),
            },
        decreases names.len() - n,
    {
        if is_among_the_labels(labels, &names[n].name) {
            match first {
                None => {
                    first = Some(n);
                },
                Some(f) => {
                    if names[n].key.id != names[f].key.id {
                        proof {
                            lemma_a_record_names_its_work(labels@, names@, f as int);
                            lemma_a_record_names_its_work(labels@, names@, n as int);
                        }
                        return None;
                    }
                },
            }
        }
        n += 1;
    }
    // Every record the labels name is one of the positions the loop saw.
    assert forall|id: Seq<char>| #[trigger] a_label_names_the_work(labels@, names@, id) implies first
        is Some && id == names@[first->0 as int].key.id@ by {
        let (k, l) = choose|k: int, l: int|
            #![trigger names@[k], labels@[l]]
            0 <= k < names@.len() && 0 <= l < labels@.len() && names@[k].key.id@ == id
                && labels@[l]@ == names@[k].name@ && labels@[l]@.len() > 0;
        assert(some_label_is(labels@, names@[k].name@));
    }
    match first {
        Some(f) => {
            proof {
                lemma_a_record_names_its_work(labels@, names@, f as int);
            }
            Some(names[f].key.id.clone())
        },
        None => None,
    }
}

pub fn amnibus_scope() -> (scopes: Vec<String>)
    ensures
        is_the_amnibus_scope_alone(scopes@),
{
    let scopes = vec!["amnibus".to_owned()];
    assert(texts(scopes@) =~= amnibus_scopes());
    scopes
}

} // verus!

#[cfg(test)]
mod spots {
    // Some values are read only by the proofs, which `cargo test` erases.
    #![allow(unused_variables)]

    use super::*;
    use vstd::pervasive::runtime_assert;
    #[allow(unused_imports)] // `verus!` needs the prelude only under the verifier
    use vstd::prelude::*;

    verus! {

    /// The literals the status tables name, told apart for the verifier.
    proof fn reveal_the_site_words()
        ensures
            "IN_STOCK"@.len() == 8,
    {
        reveal_strlit("IN_STOCK");
        reveal_strlit("PRE_ORDER");
        reveal_strlit("PRE_RESERVATION");
        reveal_strlit("SOLD_OUT");
        reveal_strlit("RESERVATION_CLOSED");
        reveal_strlit("WAITLIST");
        reveal_strlit("在庫あり");
        reveal_strlit("残りわずか");
        reveal_strlit("予約受付中");
        reveal_strlit("二次受注中");
        reveal_strlit("数量限定");
        reveal_strlit("まもなく予約開始");
        reveal_strlit("まもなく販売開始");
        reveal_strlit("在庫切れ");
        reveal_strlit("予約終了");
        reveal_strlit("取扱終了");
    }

    fn code_sign(code: &str, discontinued: bool) -> (sign: SiteSign)
        ensures
            sign matches SiteSign::Code { code: c, discontinued: d } && c@ == code@ && d
                == discontinued,
    {
        SiteSign::Code { code: code.to_owned(), discontinued }
    }

    fn label_sign(label: &str) -> (sign: SiteSign)
        ensures
            sign matches SiteSign::Label { label: l } && l@ == label@,
    {
        SiteSign::Label { label: label.to_owned() }
    }

    fn work_name(id: &str, name: &str) -> (record: Record)
        ensures
            record.key.id@ == id@,
            record.name@ == name@,
    {
        Record {
            key: MasterKey { scope: String::new(), id: id.to_owned() },
            name: name.to_owned(),
        }
    }

    /// pdd_spot: every code gives its status.
    #[test]
    fn spot_amnibus_codes() {
        proof { reveal_the_site_words(); }
        let s = status_of_sign(&code_sign("IN_STOCK", false));
        runtime_assert(matches!(s, SaleStatus::OnSale));
        let s = status_of_sign(&code_sign("PRE_ORDER", false));
        runtime_assert(matches!(s, SaleStatus::AcceptingReservations));
        let s = status_of_sign(&code_sign("PRE_RESERVATION", false));
        runtime_assert(matches!(s, SaleStatus::ComingSoon));
        let s = status_of_sign(&code_sign("SOLD_OUT", false));
        runtime_assert(matches!(s, SaleStatus::OutOfStock));
        let s = status_of_sign(&code_sign("RESERVATION_CLOSED", false));
        runtime_assert(matches!(s, SaleStatus::ReservationsClosed));
        let s = status_of_sign(&code_sign("WAITLIST", false));
        runtime_assert(matches!(s, SaleStatus::Unknown));
    }

    /// pdd_spot: every label gives its status.
    #[test]
    fn spot_amnibus_labels() {
        proof { reveal_the_site_words(); }
        let s = status_of_sign(&label_sign("残りわずか"));
        runtime_assert(matches!(s, SaleStatus::OnSale));
        let s = status_of_sign(&label_sign("数量限定"));
        runtime_assert(matches!(s, SaleStatus::AcceptingReservations));
        let s = status_of_sign(&label_sign("まもなく販売開始"));
        runtime_assert(matches!(s, SaleStatus::ComingSoon));
        let s = status_of_sign(&label_sign("在庫切れ"));
        runtime_assert(matches!(s, SaleStatus::OutOfStock));
        let s = status_of_sign(&label_sign("予約終了"));
        runtime_assert(matches!(s, SaleStatus::ReservationsClosed));
        let s = status_of_sign(&label_sign("取扱終了"));
        runtime_assert(matches!(s, SaleStatus::Unknown));
    }

    /// pdd_spot: the discontinued flag ranks below every code, and alone means end of sale.
    #[test]
    fn spot_discontinued_ranks_last() {
        proof { reveal_the_site_words(); }
        let s = status_of_sign(&code_sign("IN_STOCK", true));
        runtime_assert(matches!(s, SaleStatus::OnSale));
        let s = status_of_sign(&code_sign("SOLD_OUT", true));
        runtime_assert(matches!(s, SaleStatus::OutOfStock));
        let s = status_of_sign(&code_sign("WAITLIST", true));
        runtime_assert(matches!(s, SaleStatus::EndOfSale));
    }

    /// pdd_spot: one work matching by two names is still one work.
    #[test]
    fn spot_one_work_by_two_names() {
        proof {
            reveal_strlit("作品A");
            reveal_strlit("略称");
            reveal_strlit("w1");
        }
        let labels = vec!["作品A".to_owned(), "略称".to_owned()];
        let names = vec![work_name("w1", "作品A"), work_name("w1", "略称")];
        let chosen = choose_work(&labels, &names);
        proof {
            assert(names@[0].name@ == labels@[0]@);
            assert(a_label_names_the_work(labels@, names@, "w1"@));
            assert(is_the_only_named_work(labels@, names@, "w1"@));
            assert(chosen matches Some(id) && id@ == "w1"@);
        }
        runtime_assert(chosen.is_some());
    }

    /// pdd_spot: two works with the same name give no work.
    #[test]
    fn spot_two_works_with_one_name() {
        proof {
            reveal_strlit("作品A");
            reveal_strlit("w1");
            reveal_strlit("w2");
        }
        let labels = vec!["作品A".to_owned()];
        let names = vec![work_name("w1", "作品A"), work_name("w2", "作品A")];
        let chosen = choose_work(&labels, &names);
        proof {
            assert(names@[0].name@ == labels@[0]@);
            assert(names@[1].name@ == labels@[0]@);
            assert(a_label_names_the_work(labels@, names@, "w1"@));
            assert(a_label_names_the_work(labels@, names@, "w2"@));
            assert("w1"@[1] != "w2"@[1]);
        }
        runtime_assert(chosen.is_none());
    }

    /// pdd_spot: no matching name gives no work.
    #[test]
    fn spot_no_matching_work() {
        proof {
            reveal_strlit("作品A");
            reveal_strlit("未知の作品");
        }
        let labels = vec!["未知の作品".to_owned()];
        let names = vec![work_name("w1", "作品A")];
        let chosen = choose_work(&labels, &names);
        runtime_assert(chosen.is_none());
    }

    /// pdd_spot: the other words for accepting reservations.
    #[test]
    fn spot_reservation_words() {
        proof { reveal_the_site_words(); }
        let s = status_of_sign(&label_sign("予約受付中"));
        runtime_assert(matches!(s, SaleStatus::AcceptingReservations));
        let s = status_of_sign(&label_sign("二次受注中"));
        runtime_assert(matches!(s, SaleStatus::AcceptingReservations));
    }

    /// pdd_spot: an empty label names no work, even next to an empty nickname.
    #[test]
    fn spot_an_empty_label_names_no_work() {
        let labels = vec![String::new()];
        let names = vec![Record {
            key: MasterKey { scope: String::new(), id: String::new() },
            name: String::new(),
        }];
        let chosen = choose_work(&labels, &names);
        runtime_assert(chosen.is_none());
    }

    /// pdd_spot: a one-character label names a work.
    #[test]
    fn spot_a_one_character_name() {
        proof {
            reveal_strlit("K");
            reveal_strlit("w1");
        }
        let labels = vec!["K".to_owned()];
        let names = vec![work_name("w1", "K")];
        let chosen = choose_work(&labels, &names);
        proof {
            assert(names@[0].name@ == labels@[0]@);
            assert(a_label_names_the_work(labels@, names@, "w1"@));
            assert(is_the_only_named_work(labels@, names@, "w1"@));
        }
        runtime_assert(chosen.is_some());
    }

    /// pdd_spot: offers belong to AMNIBUS, and one product with an ID and a name can be saved.
    #[test]
    fn spot_one_writable_offer() {
        proof {
            reveal_strlit("amnibus");
            reveal_strlit("1");
        }
        let scopes = amnibus_scope();
        proof {
            assert(texts(scopes@).len() == 1);
        }
        runtime_assert(scopes.len() == 1);
        proof {
            assert(texts(scopes@)[0] == "amnibus"@);
        }
        let good = Listed {
            record: Record {
                key: MasterKey { scope: scopes[0].clone(), id: "1".to_owned() },
                name: "1".to_owned(),
            },
            sign: label_sign("1"),
            labels: Vec::new(),
        };
        let bad = Listed {
            record: Record {
                key: MasterKey { scope: scopes[0].clone(), id: String::new() },
                name: "1".to_owned(),
            },
            sign: label_sign("1"),
            labels: Vec::new(),
        };
        proof {
            assert(amnibus_scopes()[0] == good.record.key.scope@);
            assert(is_writable(good.record, amnibus_scopes()));
            assert(seq![good][0] == good);
            assert(some_item_is_writable(seq![good]));
            assert(seq![bad, good][1] == good);
            assert(some_item_is_writable(seq![bad, good]));
            assert(!some_item_is_writable(seq![bad]));
            assert(!some_item_is_writable(Seq::<Listed>::empty()));
        }
    }

    /// pdd_refute: the discontinued flag does not override stock.
    #[cfg(pdd_refute = "discontinued_overrides_stock")]
    #[test]
    fn refute_discontinued_overrides_stock() {
        proof { reveal_the_site_words(); }
        let s = status_of_sign(&code_sign("IN_STOCK", true));
        runtime_assert(matches!(s, SaleStatus::EndOfSale));
    }

    /// pdd_refute: an unknown code is not sold out.
    #[cfg(pdd_refute = "unknown_code_is_sold_out")]
    #[test]
    fn refute_unknown_code_is_sold_out() {
        proof { reveal_the_site_words(); }
        let s = status_of_sign(&code_sign("WAITLIST", false));
        runtime_assert(matches!(s, SaleStatus::OutOfStock));
    }

    /// pdd_refute: the first of two same-named works is not picked.
    #[cfg(pdd_refute = "first_of_two_works_wins")]
    #[test]
    fn refute_first_of_two_works_wins() {
        proof {
            reveal_strlit("作品A");
            reveal_strlit("w1");
            reveal_strlit("w2");
        }
        let labels = vec!["作品A".to_owned()];
        let names = vec![work_name("w1", "作品A"), work_name("w2", "作品A")];
        let chosen = choose_work(&labels, &names);
        proof {
            assert(names@[0].name@ == labels@[0]@);
            assert(names@[1].name@ == labels@[0]@);
            assert(a_label_names_the_work(labels@, names@, "w1"@));
            assert(a_label_names_the_work(labels@, names@, "w2"@));
            assert("w1"@[1] != "w2"@[1]);
        }
        runtime_assert(chosen.is_some());
    }

    } // verus!
}
