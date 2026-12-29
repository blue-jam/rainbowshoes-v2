# M2: クローラー(AMNIBUS)

状態: **レビュー中**(実装は未着手)。調査の根拠: [research/m2-crawler.md](../research/m2-crawler.md)、[research/m2-sites.md](../research/m2-sites.md)

AMNIBUS の商品一覧を1ページ読み、商品の名前、価格、販売状況、作品を保存します。詳細ページは読みません。画像は取得しません。

```mermaid
flowchart LR
  A["一覧の1ページを取得"] -->|失敗| F["取得失敗(保存しない)"]
  A -->|0件| Z["商品なし(保存しない)"]
  A --> B["DB を読む"]
  B -->|失敗| L["読み込み失敗"]
  B -->|保存できる商品がない| N["書き込めるものなし(保存しない)"]
  B --> C["状態と作品を決めて保存"]
  C -->|コミット失敗| S["保存失敗"]
  C --> D["成功"]
```

図: 1ページの巡回と、6通りの結果

## 保証すること

| ID | 保証すること | spec 関数 | 守る関数 |
| --- | --- | --- | --- |
| STAT-3 | サイトの状態のコードか表記から決まる手がかりを、STAT-1 の順で状態にする。知らないコードや表記は手がかりにしない | `the_site_sign_decides_the_status` | `status_of_sign`([domain/crawl.rs](../crates/domain/src/crawl.rs)) |
| WORK-1 | 呼び名と名前か別名が一致する作品がちょうど1つなら、その作品を付ける。0件か2件以上なら付けない | `the_only_matching_work_is_chosen` | `choose_work` |
| ING-1 | 販売ページは、商品 ID ごとに、ある行は更新し、ない ID だけ追加する。削除しない。名前が 1〜200 文字で ID が空でない商品だけを書き込む | `offers_follow_the_ingest_rules`(M1 の取り込みの規則を再利用) | `plan_changes`(M1 で証明済み) |
| CRAWL-1 | 取得か読み取りに失敗した場合と、保存できる商品が0件の場合は、何も保存しない。保存を呼ぶのは、保存できる商品があるときに1回だけ。「成功」はコミットできたときだけ返す | `the_crawl_outcome_reports_the_steps_that_ran` | `crawl_page`([app/crawl.rs](../crates/app/src/crawl.rs)) |
| (保存の条件) | 上の STAT-3、WORK-1、ING-1 に従う値だけを保存に渡せる(`requires`)。商品1件ずつ、すべてについて確かめる | `what_is_saved_follows_the_rules` | `save_page` の呼び出し側 |

## 状態の対応

| コード(新着の一覧) | 表記(作品ごとの一覧) | 状態 |
| --- | --- | --- |
| `IN_STOCK` | 在庫あり、残りわずか | 販売中 |
| `PRE_ORDER` | 予約受付中、二次受注中、数量限定 | 予約受付中 |
| `PRE_RESERVATION` | まもなく予約開始、まもなく販売開始 | 近日発売 |
| `SOLD_OUT` | 在庫切れ | 在庫切れ |
| `RESERVATION_CLOSED` | 予約終了 | 予約終了 |
| `isDiscontinued` が真 | (なし) | 販売終了の手がかり |

STAT-1 の順では販売終了が最後です。販売終了の印があっても、コードが在庫ありなら「販売中」になります。2026-12-29 に見たデータでは、この印はすべて偽でした。

知らないコードや表記は「不明」になり、STAT-2 により既定の一覧と通知に含まれます。件数をログに出します。

## 例

```gherkin
Scenario: 同じ名前の作品が2つある
  Given 作品 w1 と w2 の名前がどちらも「作品A」
  When 呼び名が「作品A」の商品を読む
  Then 作品を付けずに保存する

Scenario: ページの構造が変わって商品が読めない
  Given 一覧から読めた商品が0件
  When 巡回する
  Then 何も保存せず、「商品なし」を返す
```

## 決定と仮定

| 項目 | 内容 | 状態 |
| --- | --- | --- |
| 対象 | M2 は AMNIBUS だけ。SuperGroupies、COSPA、アソビストアは M8 | 仮定(確認する) |
| 作品の一致 | 上の WORK-1。モデルでの判定(PLAN の WORK-1 の後半)は M3 | 仮定(確認する) |
| 取得の量 | 1時間ごとに新着の一覧。作品ごとの一覧は、古い順に、1作品を1日1回まで。合計で1日 1,000 回まで | 仮定(確認する) |
| 取得の間隔 | 16秒以上。robots.txt の Crawl-delay が長ければそれに従う | 仮定 |
| 拒否された場合 | 403、429、確認画面が返ったら止める。User-Agent は変えない | 仮定 |
| 価格 | 単品(最小)の価格 | 仮定 |
| 作品がない商品 | 作品を空にして保存する。以前に付いた作品は、空で上書きしない | 仮定 |

## 証明せずに信頼すること

`ensures` が述べるのは、操作の記録と、返す値がページやスナップショットの内容と同じことだけです。下の表の内容はテストで確かめます。

| 前提 | 関数 | 確認方法 |
| --- | --- | --- |
| robots.txt が許すページだけを、間隔を空けて取得する。HTML と JSON を正しく読む | `fetch_page` | 代わりのサーバーと、自作の HTML |
| 読んだ商品を順に写す。名前と呼び名は NFKC でそろえ、「」『』の中も候補にする | `listed_items` | 自作の HTML |
| 1つのトランザクションで読む。販売ページの URL は一意制約で重ならない | `begin_crawl`、`offer_keys`、`work_names` | PostgreSQL の結合テスト |
| 価格と URL を書く。初回の登録日時と、付いた作品を残す。削除しない。コミットを確認してから true を返す | `save_page` | PostgreSQL の結合テスト |

## 保証しないこと

| 内容 | 扱い |
| --- | --- |
| 次に読むページの選び方、1日の上限、worker の定期実行 | テストで確かめる |
| 新着50件に一度も出ない新しい作品の商品 | 取りこぼす可能性がある |
| サイトから消えた商品の状態 | 最後に見た状態のまま残る |
| 201文字以上の名前の商品 | 保存しない(新着50件の最大は56文字) |
| 抽出件数が急に0になったときの管理者への通知 | 記録とエラーログまで。通知の手段は M2 にはない |

## 検査

| 対象 | コマンド | 結果(2026-12-29) |
| --- | --- | --- |
| domain | `cargo verus verify --fwd-verus-args-to roots --tests` | 61 件成功。`pdd_refute` 3件は Verus が拒否 |
| app | `cargo verus verify --fwd-verus-args-to roots --lib --profile test` | 13 件成功。`pdd_refute` 1件は Verus が拒否 |
| 仕様の変異テスト | `pdd-kit tool verus mutate --kind spec` | 生き残り 0(domain 44 件、app 52 件を検出) |

trust gate(CI の検査)は両クレートで通ります。そのために `crates/app/tests/` の3ファイルへ `use vstd::prelude::*;` を足しました。

関数の本体はまだありません(`unimplemented!`)。テスト例の `cargo test` は、実装するまで失敗します。
