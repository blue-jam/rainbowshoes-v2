# M1: ページングと販売状況の仕様

状態: **承認済み**(2026-12-29、[回答](pdd-chat:pkce56f90b?at=2026-12-29T00%3A29%3A50.670Z&claude=4ccc6628-6719-4fac-a232-6971c1205cc9))

## 保証すること

| ID | 保証すること | spec 関数 | 守る関数 |
| --- | --- | --- | --- |
| PAGE-1 | 1ページの件数は、要求が 1 未満なら 1、100 を超えるなら 100、それ以外は要求のまま | `per_page_is_limited_to_1_through_100` | `page_window`([paging.rs](../crates/domain/src/paging.rs)) |
| PAGE-1 | ページ番号は、負なら 0、それ以外は要求のまま(0 始まり) | `a_negative_page_becomes_page_0` | 同上 |
| PAGE-1 | offset は「ページ番号 × 件数」。64 ビット整数の最大値を超える場合は最大値 | `offset_counts_the_earlier_rows_without_overflow` | 同上 |
| STAT-1 | 手がかりが複数あるときは、下の表の順で最初のものを状態にする。なければ不明 | `the_first_sign_in_priority_order_decides` | `determine_status`([sale_status.rs](../crates/domain/src/sale_status.rs)) |
| STAT-2 | 既定の一覧に含めるのは、下の表で「含める」の状態だけ | `only_on_sale_reserving_soon_and_unknown_are_listed` | `is_listed_by_default` |

どの関数も前提条件(`requires`)はありません。どんな入力も受け付けます。

## 販売状況

| 優先順 | 状態 | 型の値 | 既定の検索と通知 |
| --- | --- | --- | --- |
| 1 | 販売中 | `OnSale` | 含める |
| 2 | 予約受付中 | `AcceptingReservations` | 含める |
| 3 | 近日発売 | `ComingSoon` | 含める |
| 4 | 在庫切れ | `OutOfStock` | 含めない |
| 5 | 予約終了 | `ReservationsClosed` | 含めない |
| 6 | 販売終了 | `EndOfSale` | 含めない |
| (手がかりなし) | 不明 | `Unknown` | 含める |

## ページングの例

| 要求(ページ、件数) | 結果(ページ、件数、offset) |
| --- | --- |
| 2、20 | 2、20、40 |
| -1、0 | 0、1、0 |
| 3、1000 | 3、100、300 |
| 最大値、100 | 最大値、100、最大値 |

## この段階で保証しないこと

| 内容 | いつ扱うか |
| --- | --- |
| 検索、一覧、通知がこれらの関数を実際に使うこと | M4、M6 |
| 通販サイトのページから手がかりを正しく見つけること | M2(fixture テスト) |
| 件数を省略したときの既定値(現行は 20) | M4 |
| OpenSearch は、先頭から 10,000 件より後ろを既定では返さない。offset の上限を決める必要がある | M4(仕様を変える場合は再承認) |

## 証明せずに信頼すること

追加の前提はありません。どちらも I/O のない計算です。
