Status: ready to prove

# M2: クローラー(AMNIBUS)

| Author(s) | Tags |
| --------- | ---- |
| blue_jam  | `crawler`, `amnibus`, `verus` |

# Summary

- **What it does:** AMNIBUS の商品一覧を1ページ読み、商品の名前、価格、販売状況、作品を保存します。詳細ページは読みません。画像は取得しません。
- **Entrypoints:**
  - `巡回1回` → `crawl_page`: AMNIBUS の一覧を1ページ読み、商品の名前、価格、販売状況、作品を保存します.

[Research](../research/m2-crawler.md) · [Proof strategy](../research/m2-crawler.md#proof-strategy) · [サイトの調査](../research/m2-sites.md)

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

**Caption:** 1ページの巡回と、6通りの結果です。保存するのは、いちばん下の「成功」の道だけです。

詳細ページは読みません。画像は取得しません。

**保証すること**

| ID | 保証すること | spec 関数 | 守る関数 |
| --- | --- | --- | --- |
| STAT-3 | サイトの状態のコードか表記から決まる手がかりを、STAT-1 の順で状態にする。知らないコードや表記は手がかりにしない | `the_site_sign_decides_the_status` | `status_of_sign`([domain/crawl.rs](../crates/domain/src/crawl.rs)) |
| WORK-1 | 呼び名と名前か別名が一致する作品がちょうど1つなら、その作品を付ける。0件か2件以上なら付けない | `the_only_matching_work_is_chosen` | `choose_work` |
| ING-1(追加か更新かの判断) | 販売ページは、商品 ID ごとに、ある行は更新し、ない ID だけ追加する。削除しない。名前が 1〜200 文字で ID が空でない商品だけを書き込む。初回の登録日時を変えないことと SQL は、証明せずテストで確かめる | `offers_follow_the_ingest_rules`(M1 の取り込みの規則を再利用) | `plan_changes`(M1 で証明済み) |
| CRAWL-1 | 取得か読み取りに失敗した場合と、保存できる商品が0件の場合は、何も保存しない。保存を呼ぶのは、保存できる商品があるときに1回だけ(`save_page` の `requires` でも求める)。「成功」はコミットできたときだけ返す | `the_crawl_outcome_reports_the_steps_that_ran` | `crawl_page`([app/crawl.rs](../crates/app/src/crawl.rs)) |
| (保存の条件) | 上の STAT-3、WORK-1、ING-1 に従う値だけを保存に渡せる(`requires`)。商品1件ずつ、すべてについて確かめる | `what_is_saved_follows_the_rules` | `save_page` の呼び出し側 |

**状態の対応**

| コード(新着の一覧) | 表記(作品ごとの一覧) | 状態 |
| --- | --- | --- |
| `IN_STOCK` | 在庫あり、残りわずか | 販売中 |
| `PRE_ORDER` | 予約受付中、二次受注中、数量限定 | 予約受付中 |
| `PRE_RESERVATION` | まもなく予約開始、まもなく販売開始 | 近日発売 |
| `SOLD_OUT` | 在庫切れ | 在庫切れ |
| `RESERVATION_CLOSED` | 予約終了 | 予約終了 |
| `isDiscontinued` が真 | (なし) | 販売終了の手がかり |

STAT-1 の順では販売終了が最後です。販売終了の印があっても、コードが在庫ありなら「販売中」になります。2026-12-29 に見たデータでは、この印はすべて偽でした。

知らないコードや表記は、販売終了の印がなければ「不明」になり、STAT-2 により既定の一覧と通知に含まれます。件数をログに出します。

**証明せずに信頼すること**

`ensures` が述べるのは、操作の記録、返す値がページやスナップショットの内容と同じこと、保存済みの販売ページのキーが重ならないことだけです。下の表の内容はテストで確かめます。

| 前提 | 関数 | 確認方法 |
| --- | --- | --- |
| robots.txt が許すページだけを、間隔を空けて取得する。HTML と JSON を正しく読み、一覧がないか項目が1件でも読めなければ失敗にする | `fetch_page` | 代わりのサーバーと、自作の HTML |
| 読んだ商品を順に写し、キーはサイト名 `amnibus` と商品 ID にする(保存済みのキーも同じ形)。商品の呼び名は、M1 の作品名と同じ正規化(NFKC、制御文字の除去、空白の統一)をかけ、「」『』の中も候補にする | `listed_items` | 自作の HTML |
| 1つのトランザクションで読む。販売ページは(サイト、商品 ID)の一意制約で重ならない | `begin_crawl`、`offer_keys`、`work_names` | PostgreSQL の結合テスト |
| 価格と URL を書く。初回の登録日時を残す。作品が空のときは、付いている作品を残す。削除しない。不明の件数をログに出す。コミットを確認してから true を返す。COMMIT の応答が失われた場合は、「保存失敗」でも保存されていることがある | `save_page` | PostgreSQL の結合テスト |

**保証しないこと**

| 内容 | 扱い |
| --- | --- |
| 次に読むページの選び方、1日の上限、worker の定期実行 | テストで確かめる |
| 新着50件に一度も出ない新しい作品の商品 | 取りこぼす可能性がある |
| サイトから消えた商品の状態 | 最後に見た状態のまま残る |
| 201文字以上の名前の商品 | 保存しない(新着50件の最大は56文字) |
| 作品の一覧の途中のページが読めない間の、その後ろのページ | 毎日そのページで止まり、後ろは読まない |
| 抽出件数が急に0になったときの管理者への通知 | 記録とエラーログまで。通知の手段は M2 にはない |
| robots.txt が読めないか停止中で、新着の一覧を取得しなかった場合 | 読んだ扱いになり、次の新着は1時間後 |
| 拒否を記録できないまま worker が再起動した場合 | 拒否を忘れて、また取得する |
| 503 の `Retry-After` | 見ない。10分(Crawl-delay が長ければそちら)だけ空ける |
| 作品が違う複数の ID の一覧(`1,82`)に同じ商品が載る場合 | 巡回した一覧の呼び名で作品を付け直す。実サイトで起きるかは未確認 |
| robots.txt の `%2C` などの符号化と、版つきの `User-agent: rainbowshoes/0.1` | 照合しない |

**実装で決めたこと(2026-12-30)**

承認した仕様にない動作です。`requires`、`ensures`、テスト例は変えていません。

| 項目 | 内容 |
| --- | --- |
| 読めたことの確認(作品の一覧) | `itemCards` の中に、総件数とページ番号から決まる枚数(最大50)の別々の商品のカードがすべて読めなければ、取得失敗。状態か価格が空のカードも取得失敗 |
| 上限 | 新着の一覧は500件、1作品は100ページ、作品の呼び名は400文字まで。超えた呼び名は作品に使わず、その作品の一覧も読まない。作品 ID の並びが200文字を超える場合も同じ |
| 1日の回数の配分 | 作品の一覧は、その日の残りの新着の回数(1時間に1回)と2回分を残して止まる |
| 失敗した作品 | その日はもう読まない。robots.txt が読めないなど、ページを取得していない場合は、次も同じ作品を読む |
| robots.txt が読めない、ページが200以外か届かない | 間隔の20倍(10分)と Crawl-delay の長い方だけ空ける。リダイレクトは追わず、自動の再送もしない |
| robots.txt が禁止する作品 | 訪問済みにして、次の作品へ進む |
| 拒否を DB に記録できない | 記録できるまで取得しない |
| 確認画面の判定 | 202、WAF のヘッダー、または200以外か読めない応答の本文、またはリダイレクト先にある `captcha` などの語(大文字と小文字は区別しない) |
| 価格 | 価格は、要素に1つだけある `¥` の後の数字(数字の後ろは、なにもないか「（税込）」だけ。桁区切りは3桁ごと)。新着の一覧の価格が null の場合は、価格を空で書く |
| 作品ごとの一覧の記録 | 新着の一覧にあった作品 ID と呼び名を、保存と同じトランザクションで `site_works` に書く |
| 巡回の有効化 | `CRAWL_AMNIBUS=on` のときだけ(本番の compose で指定。ローカルで試す `compose.local.yaml` は `off`) |
| 再開 | `worker resume-crawl`。手動の1回の取得は `worker crawl-arrivals` |

## Decisions

- **承認。** **Answer:** 2026-12-30、利用者「この仕様を承認します」。Gemini と Claude のレビューは2回目で両方承認。承認後に、内容を変えずに文書の形式を直しました。

| 項目 | 内容 | 状態 |
| --- | --- | --- |
| 対象 | M2 は AMNIBUS だけ。SuperGroupies、COSPA、アソビストアは M8 | 仮定(確認する) |
| 作品の一致 | 上の WORK-1。モデルでの判定(PLAN の WORK-1 の後半)は M3 | 仮定(確認する) |
| 取得の量 | 1時間ごとに新着の一覧。作品ごとの一覧は、古い順に、1作品を1日1回まで。合計で1日 1,000 回まで | 仮定(確認する) |
| 取得の間隔 | 30秒以上。robots.txt の Crawl-delay が長ければそれに従う | **決定**(「取得間隔は30秒以上にして」[回答](pdd-chat:pk3194002a?at=2026-12-29T15%3A04%3A19.154Z&claude=4e6e5c09-d6c3-4d90-9200-da89fdf6bb09)) |
| 拒否された場合 | 403、429、確認画面が返ったら止める。User-Agent は変えない | 仮定 |
| 価格 | 単品(最小)の価格 | 仮定 |
| 作品がない商品 | 作品を空にして保存する。以前に付いた作品は、空で上書きしない。同名の作品が後から増えても残る。別の作品が1つに決まった場合は上書きする | 仮定 |
| 販売ページの同一性 | (サイト、商品 ID)で一意。URL は商品 ID から作る(PLAN は URL で一意) | 仮定 |
| 読めない項目 | 1件でも読めなければ、そのページは保存しない | 仮定 |

# Entrypoints

## 1. `巡回1回` → [`crawl_page`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L433)

- **Description:** AMNIBUS の一覧を1ページ読み、商品の名前、価格、販売状況、作品を保存します.

### Formal Spec

<details>
<summary>Formal spec</summary>

[`app/src/crawl.rs:432-441`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L432-L441)

```rust
/// The crawl of one page.
pub async fn crawl_page(crawler: &mut Crawler) -> (outcome: CrawlOutcome)
    ensures
        // 取得か読み取りに失敗した場合と、保存できる商品が0件の場合は、何も保存しない
        // 「成功」はコミットできたときだけ返し、結果は実行した操作と一致する
        the_crawl_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).steps(),
            final(crawler).steps(),
        ),
```

[`domain/src/crawl.rs:143-146`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L143-L146)

```rust
pub fn status_of_sign(sign: &SiteSign) -> (status: SaleStatus)
    ensures
        // サイトの状態のコードか表記から決まる手がかりを、STAT-1 の順で状態にし、知らないコードや表記は手がかりにしない
        the_site_sign_decides_the_status(*sign, status),
```

[`domain/src/crawl.rs:217-220`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L217-L220)

```rust
pub fn choose_work(labels: &Vec<String>, names: &Vec<Record>) -> (chosen: Option<String>)
    ensures
        // 呼び名と名前か別名が一致する作品がちょうど1つならその作品を付け、0件か2件以上なら付けない
        the_only_matching_work_is_chosen(labels@, names@, chosen),
```

</details>

### Invariants

<details>
<summary>取得か読み取りに失敗した場合と、保存できる商品が0件の場合は、何も保存しない</summary>

```mermaid
flowchart TD
  a{"1ページを読めた?"} -->|いいえ| f["取得失敗。保存しない"]
  a -->|はい| b{"保存できる商品がある?"}
  b -->|いいえ| n["商品なし、または書き込めるものなし。保存しない"]
  b -->|はい| s["保存を1回呼ぶ"]
```

**Caption:** 保存を呼ぶのは、ページが読めて、保存できる商品があるときだけです。

**Formal spec**

[`app/src/crawl.rs:432-441`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L432-L441)

```rust
/// The crawl of one page.
pub async fn crawl_page(crawler: &mut Crawler) -> (outcome: CrawlOutcome)
    ensures
        // 取得か読み取りに失敗した場合と、保存できる商品が0件の場合は、何も保存しない
        the_crawl_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).steps(),
            final(crawler).steps(),
        ),
```

[`app/src/crawl.rs:133-145`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L133-L145)

```rust
/// CRAWL-1: 取得か読み取りに失敗した場合と、保存できる商品が0件の場合は、何も保存しない。
/// 保存を呼ぶのは、保存できる商品があるときに1回だけ。「成功」はコミットできたときだけ返す。
pub open spec fn the_crawl_outcome_reports_the_steps_that_ran(
    outcome: CrawlOutcome,
    before: Seq<CrawlStep>,
    after: Seq<CrawlStep>,
) -> bool {
    exists|ran: Seq<CrawlStep>|
        {
            &&& after == #[trigger] (before + ran)
            &&& the_steps_of_the_outcome(outcome, ran)
        }
}
```

[`app/src/crawl.rs:147-175`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L147-L175)

```rust
/// The outside steps each outcome stands for.
pub open spec fn the_steps_of_the_outcome(outcome: CrawlOutcome, ran: Seq<CrawlStep>) -> bool {
    match outcome {
        CrawlOutcome::FetchFailed => ran == seq![CrawlStep::Fetched(None)],
        CrawlOutcome::NoItems => ran == seq![CrawlStep::Fetched(Some(Seq::<Listed>::empty()))],
        CrawlOutcome::LoadFailed => exists|items: Seq<Listed>|
            items.len() > 0 && ran == #[trigger] seq![
                CrawlStep::Fetched(Some(items)),
                CrawlStep::Began(false),
            ],
        CrawlOutcome::NothingWritable => exists|items: Seq<Listed>|
            items.len() > 0 && !some_item_is_writable(items) && ran == #[trigger] seq![
                CrawlStep::Fetched(Some(items)),
                CrawlStep::Began(true),
            ],
        CrawlOutcome::SaveFailed => exists|items: Seq<Listed>|
            some_item_is_writable(items) && ran == #[trigger] seq![
                CrawlStep::Fetched(Some(items)),
                CrawlStep::Began(true),
                CrawlStep::Saved(false),
            ],
        CrawlOutcome::Committed => exists|items: Seq<Listed>|
            some_item_is_writable(items) && ran == #[trigger] seq![
                CrawlStep::Fetched(Some(items)),
                CrawlStep::Began(true),
                CrawlStep::Saved(true),
            ],
    }
}
```

[`app/src/crawl.rs:119-131`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L119-L131)

```rust
/// What one save may write. There is no save without a product that can be saved.
pub open spec fn what_is_saved_follows_the_rules(
    snapshot: Snapshot,
    page: Page,
    changes: Seq<Change>,
    statuses: Seq<SaleStatus>,
    works: Seq<Option<String>>,
) -> bool {
    &&& some_item_is_writable(page.items())
    &&& offers_follow_the_ingest_rules(snapshot.offers(), page.items(), changes)
    &&& statuses_follow_the_site_signs(page.items(), statuses)
    &&& works_follow_the_matching_rule(page.items(), snapshot.work_names(), works)
}
```

[`domain/src/crawl.rs:132-136`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L132-L136)

```rust
/// At least one listed product can be saved.
pub open spec fn some_item_is_writable(items: Seq<Listed>) -> bool {
    exists|i: int|
        0 <= i < items.len() && is_writable((#[trigger] items[i]).record, amnibus_scopes())
}
```

[`domain/src/crawl.rs:112-115`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L112-L115)

```rust
/// The scope every offer of AMNIBUS has.
pub open spec fn amnibus_scopes() -> Seq<Seq<char>> {
    seq!["amnibus"@]
}
```

[`domain/src/crawl.rs:279-281`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L279-L281)

```rust
pub fn amnibus_scope() -> (scopes: Vec<String>)
    ensures
        is_the_amnibus_scope_alone(scopes@),
```

**Tests**

<details>
<summary>Scenario: ID と名前がある商品だけが保存できる</summary>

```gherkin
@test @proved @spot_one_writable_offer
Scenario: ID と名前がある商品だけが保存できる
  Given ID と名前がある商品と、ID が空の商品
  When  保存できる商品があるか調べる
  Then  ID と名前がある商品を含めば、ある
  And   ID が空の商品だけ、または0件なら、ない
```

</details>

<details>
<summary>Scenario: 一覧が空のページは、成功にならない</summary>

```gherkin
@test @proved @spot_an_empty_page_is_not_a_success
Scenario: 一覧が空のページは、成功にならない
  Given 読んだ商品が0件という操作の記録
  When  その記録に合う結果を調べる
  Then  「商品なし」は合う
  And   「成功」は合わない
```

</details>

<details>
<summary>Scenario: 保存できる商品がないページは、保存に渡せない</summary>

```gherkin
@test @proved @spot_nothing_to_save_is_not_saved
Scenario: 保存できる商品がないページは、保存に渡せない
  Given 商品が0件のページ
  When  保存の前提を調べる
  Then  前提は満たされない
```

</details>

<details>
<summary>Scenario: 取得に失敗したのに保存した記録は、取得失敗にならない</summary>

```gherkin
@test @refuted @refute_fetch_failure_saves
Scenario: 取得に失敗したのに保存した記録は、取得失敗にならない
  Given 取得に失敗して、保存に成功した操作の記録
  When  それを「取得失敗」だと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 空の一覧や読めない一覧は、何も保存しない</summary>

```gherkin
@integration @passed
Scenario: 空の一覧や読めない一覧は、何も保存しない
  Given 代わりの通販サイトが、空か壊れた一覧を返す
  When  巡回する
  Then  商品も販売ページも保存されない
```

</details>

</details>

<details>
<summary>「成功」はコミットできたときだけ返し、結果は実行した操作と一致する</summary>

```mermaid
flowchart LR
  f["取得"] --> l["DB を読む"] --> s["保存"]
  l -->|失敗| lf["読み込み失敗"]
  s -->|コミット失敗| sf["保存失敗"]
  s -->|コミット成功| ok["成功"]
```

**Caption:** 「成功」になる道は、コミットに成功した道だけです。

**Formal spec**

[`app/src/crawl.rs:432-441`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L432-L441)

```rust
/// The crawl of one page.
pub async fn crawl_page(crawler: &mut Crawler) -> (outcome: CrawlOutcome)
    ensures
        // 「成功」はコミットできたときだけ返し、結果は実行した操作と一致する
        the_crawl_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).steps(),
            final(crawler).steps(),
        ),
```

[`app/src/crawl.rs:231-243`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L231-L243)

```rust
// TRUSTED: returns a page only when robots.txt allows the address, the shop rested at least the
// crawler's interval (30 seconds in the worker, longer if robots.txt asks), the response arrived
// and every entry of its product list was read. A missing or unreadable list, or one unreadable
// entry, gives None; a well-formed empty list gives a page with no items (shops/client.rs,
// shops/amnibus.rs). The `ensures` states none of this. Tested against a stand-in shop in
// tests/crawl.rs.
#[verifier::external_body]
pub async fn fetch_page(crawler: &mut Crawler) -> (page: Option<Page>)
    ensures
        the_page_fetch_was_recorded(old(crawler).steps(), final(crawler).steps(), page),
```

[`app/src/crawl.rs:177-191`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L177-L191)

```rust
/// The fetch was recorded with what it read.
pub open spec fn the_page_fetch_was_recorded(
    before: Seq<CrawlStep>,
    after: Seq<CrawlStep>,
    page: Option<Page>,
) -> bool {
    after == before.push(
        CrawlStep::Fetched(
            match page {
                Some(p) => Some(p.items()),
                None => None,
            },
        ),
    )
}
```

[`app/src/crawl.rs:285-292`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L285-L292)

```rust
// TRUSTED: opens one transaction, locks out other saves and reads the site's offers and the work
// names (shops/store.rs); a unique constraint on (site, site's product ID) keeps the offers' keys
// apart. Tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub async fn begin_crawl(crawler: &mut Crawler) -> (snapshot: Option<Snapshot>)
    ensures
        the_page_load_was_recorded(old(crawler).steps(), final(crawler).steps(), snapshot is Some),
        the_offers_have_distinct_keys(snapshot),
```

[`app/src/crawl.rs:193-200`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L193-L200)

```rust
/// The step was recorded, saying whether a transaction was opened.
pub open spec fn the_page_load_was_recorded(
    before: Seq<CrawlStep>,
    after: Seq<CrawlStep>,
    ok: bool,
) -> bool {
    after == before.push(CrawlStep::Began(ok))
}
```

[`app/src/crawl.rs:202-209`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L202-L209)

```rust
/// The step was recorded, saying whether the transaction was committed.
pub open spec fn the_page_save_was_recorded(
    before: Seq<CrawlStep>,
    after: Seq<CrawlStep>,
    ok: bool,
) -> bool {
    after == before.push(CrawlStep::Saved(ok))
}
```

**Tests**

<details>
<summary>Scenario: コミットに失敗した保存は、成功にならない</summary>

```gherkin
@test @proved @spot_a_failed_commit_is_not_a_success
Scenario: コミットに失敗した保存は、成功にならない
  Given 読み込みに成功し、保存に失敗した操作の記録
  When  その記録に合う結果を調べる
  Then  「成功」は合わない
```

</details>

<details>
<summary>Scenario: 6通りの結果は、それぞれの操作の記録に対応する</summary>

```gherkin
@test @proved @spot_the_steps_of_each_outcome
Scenario: 6通りの結果は、それぞれの操作の記録に対応する
  Given 結果ごとの操作の記録
  When  記録に合う結果を調べる
  Then  各結果は自分の記録に合う
  And   保存できる商品がなければ、読み込み失敗、保存失敗の記録にならない
```

</details>

<details>
<summary>Scenario: 外への操作は記録され、アダプタは受け取った内容を写す</summary>

```gherkin
@test @proved @spot_the_adapters_record_and_copy
Scenario: 外への操作は記録され、アダプタは受け取った内容を写す
  Given 空の操作の記録
  When  読み込みと保存を1つずつ足す
  Then  足した記録は各操作の条件を満たす
  And   写した内容はページやスナップショットと同じと言える
```

</details>

<details>
<summary>Scenario: コミットに失敗すると、保存失敗になる</summary>

```gherkin
@integration @passed
Scenario: コミットに失敗すると、保存失敗になる
  Given DB がコミットを拒否する
  When  巡回する
  Then  「保存失敗」を返す
  And   商品は保存されない
```

</details>

</details>

<details>
<summary>サイトの状態のコードか表記から決まる手がかりを、STAT-1 の順で状態にし、知らないコードや表記は手がかりにしない</summary>

```mermaid
flowchart TD
  s["コードか表記"] --> k{"知っている?"}
  k -->|はい| h["STAT-1 の順で状態を決める"]
  k -->|いいえ| d{"販売終了の印がある?"}
  d -->|はい| e["販売終了"]
  d -->|いいえ| u["不明"]
```

**Caption:** 知らないコードや表記は、勝手に在庫切れなどにしません。

**Formal spec**

[`app/src/crawl.rs:432-441`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L432-L441)

```rust
/// The crawl of one page.
pub async fn crawl_page(crawler: &mut Crawler) -> (outcome: CrawlOutcome)
    ensures
        the_crawl_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).steps(),
            final(crawler).steps(),
        ),
```

[`domain/src/crawl.rs:143-146`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L143-L146)

```rust
pub fn status_of_sign(sign: &SiteSign) -> (status: SaleStatus)
    ensures
        // サイトの状態のコードか表記から決まる手がかりを、STAT-1 の順で状態にし、知らないコードや表記は手がかりにしない
        the_site_sign_decides_the_status(*sign, status),
```

[`app/src/crawl.rs:91-102`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L91-L102)

```rust
/// The statuses to save are the ones the site's signs decide, product by product.
pub open spec fn statuses_follow_the_site_signs(
    items: Seq<Listed>,
    statuses: Seq<SaleStatus>,
) -> bool {
    &&& statuses.len() == items.len()
    &&& forall|i: int|
        0 <= i < items.len() ==> the_site_sign_decides_the_status(
            (#[trigger] items[i]).sign,
            statuses[i],
        )
}
```

[`domain/src/crawl.rs:64-74`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L64-L74)

```rust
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
```

[`domain/src/crawl.rs:39-49`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L39-L49)

```rust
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
```

[`domain/src/crawl.rs:51-62`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L51-L62)

```rust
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
```

**Tests**

<details>
<summary>Scenario: 新着の一覧の各コードが状態になる</summary>

```gherkin
@test @proved @spot_amnibus_codes
Scenario: 新着の一覧の各コードが状態になる
  Given 販売終了の印がないコード
  When  状態を決める
  Then  IN_STOCK は販売中、PRE_ORDER は予約受付中、PRE_RESERVATION は近日発売
  And   SOLD_OUT は在庫切れ、RESERVATION_CLOSED は予約終了、WAITLIST は不明
```

</details>

<details>
<summary>Scenario: 作品の一覧の各表記が状態になる</summary>

```gherkin
@test @proved @spot_amnibus_labels
Scenario: 作品の一覧の各表記が状態になる
  Given カードの表記
  When  状態を決める
  Then  残りわずかは販売中、数量限定は予約受付中、まもなく販売開始は近日発売
  And   在庫切れは在庫切れ、予約終了は予約終了、取扱終了は不明
```

</details>

<details>
<summary>Scenario: 予約受付中と二次受注中は、予約受付中になる</summary>

```gherkin
@test @proved @spot_reservation_words
Scenario: 予約受付中と二次受注中は、予約受付中になる
  Given 予約受付中と二次受注中の表記
  When  状態を決める
  Then  どちらも予約受付中
```

</details>

<details>
<summary>Scenario: 販売終了の印は、どのコードより後に扱う</summary>

```gherkin
@test @proved @spot_discontinued_ranks_last
Scenario: 販売終了の印は、どのコードより後に扱う
  Given 販売終了の印があるコード
  When  状態を決める
  Then  IN_STOCK は販売中、SOLD_OUT は在庫切れ、WAITLIST は販売終了
```

</details>

<details>
<summary>Scenario: 先頭を含むすべての商品に、状態と作品が必要になる</summary>

```gherkin
@test @proved @spot_every_product_is_covered
Scenario: 先頭を含むすべての商品に、状態と作品が必要になる
  Given 商品が0件か1件の一覧
  When  保存する状態と作品の条件を調べる
  Then  1件の商品に状態や作品がなければ条件を満たさない
  And   規則と違う状態や作品は条件を満たさない
```

</details>

<details>
<summary>Scenario: 販売終了の印は、在庫ありを上書きしない</summary>

```gherkin
@test @refuted @refute_discontinued_overrides_stock
Scenario: 販売終了の印は、在庫ありを上書きしない
  Given IN_STOCK で販売終了の印がある
  When  販売終了だと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 知らないコードは在庫切れにならない</summary>

```gherkin
@test @refuted @refute_unknown_code_is_sold_out
Scenario: 知らないコードは在庫切れにならない
  Given WAITLIST というコード
  When  在庫切れだと主張する
  Then  Verus は主張を拒否する
```

</details>

</details>

<details>
<summary>呼び名と名前か別名が一致する作品がちょうど1つならその作品を付け、0件か2件以上なら付けない</summary>

```mermaid
flowchart TD
  l["呼び名「作品A」"] --> c{"一致する作品の数"}
  c -->|1| one["その作品を付ける"]
  c -->|0 か 2以上| none["作品を付けない"]
```

**Caption:** 同じ名前の作品が2つあるときは、どちらも付けません。

**Formal spec**

[`app/src/crawl.rs:432-441`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L432-L441)

```rust
/// The crawl of one page.
pub async fn crawl_page(crawler: &mut Crawler) -> (outcome: CrawlOutcome)
    ensures
        the_crawl_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).steps(),
            final(crawler).steps(),
        ),
```

[`domain/src/crawl.rs:217-220`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L217-L220)

```rust
pub fn choose_work(labels: &Vec<String>, names: &Vec<Record>) -> (chosen: Option<String>)
    ensures
        // 呼び名と名前か別名が一致する作品がちょうど1つならその作品を付け、0件か2件以上なら付けない
        the_only_matching_work_is_chosen(labels@, names@, chosen),
```

[`app/src/crawl.rs:104-117`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L104-L117)

```rust
/// The works to save are the ones the matching rule chooses, product by product.
pub open spec fn works_follow_the_matching_rule(
    items: Seq<Listed>,
    names: Seq<Record>,
    works: Seq<Option<String>>,
) -> bool {
    &&& works.len() == items.len()
    &&& forall|i: int|
        0 <= i < items.len() ==> the_only_matching_work_is_chosen(
            (#[trigger] items[i]).labels@,
            names,
            works[i],
        )
}
```

[`domain/src/crawl.rs:99-110`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L99-L110)

```rust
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
```

[`domain/src/crawl.rs:88-97`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L88-L97)

```rust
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
```

[`domain/src/crawl.rs:76-86`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L76-L86)

```rust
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
```

**Tests**

<details>
<summary>Scenario: 2つの名前で一致しても、作品は1つ</summary>

```gherkin
@test @proved @spot_one_work_by_two_names
Scenario: 2つの名前で一致しても、作品は1つ
  Given 作品 w1 の名前が「作品A」と「略称」
  When  両方を呼び名にして作品を選ぶ
  Then  w1 を選ぶ
```

</details>

<details>
<summary>Scenario: 同じ名前の作品が2つあれば、付けない</summary>

```gherkin
@test @proved @spot_two_works_with_one_name
Scenario: 同じ名前の作品が2つあれば、付けない
  Given 作品 w1 と w2 の名前がどちらも「作品A」
  When  呼び名「作品A」で選ぶ
  Then  作品を選ばない
```

</details>

<details>
<summary>Scenario: 一致する名前がなければ、付けない</summary>

```gherkin
@test @proved @spot_no_matching_work
Scenario: 一致する名前がなければ、付けない
  Given 作品 w1 の名前が「作品A」
  When  呼び名「未知の作品」で選ぶ
  Then  作品を選ばない
```

</details>

<details>
<summary>Scenario: 空の呼び名は、空の別名があっても一致しない</summary>

```gherkin
@test @proved @spot_an_empty_label_names_no_work
Scenario: 空の呼び名は、空の別名があっても一致しない
  Given 名前が空の作品
  When  空の呼び名で選ぶ
  Then  作品を選ばない
```

</details>

<details>
<summary>Scenario: 1文字の呼び名でも一致する</summary>

```gherkin
@test @proved @spot_a_one_character_name
Scenario: 1文字の呼び名でも一致する
  Given 作品 w1 の名前が「K」
  When  呼び名「K」で選ぶ
  Then  作品を選ぶ
```

</details>

<details>
<summary>Scenario: 同じ名前の2つの作品のうち、先のものは選ばない</summary>

```gherkin
@test @refuted @refute_first_of_two_works_wins
Scenario: 同じ名前の2つの作品のうち、先のものは選ばない
  Given 作品 w1 と w2 の名前がどちらも「作品A」
  When  作品が選ばれると主張する
  Then  Verus は主張を拒否する
```

</details>

</details>

<details>
<summary>販売ページは商品 ID ごとに、ある行は更新してない ID だけ追加し、名前が1〜200文字で ID が空でない商品だけを書き、削除しない</summary>

```mermaid
flowchart LR
  subgraph 前
    a["ID 1 の行"]
  end
  subgraph 後
    b["ID 1 を更新"]
    c["ID 2 を追加"]
  end
  前 -->|ID 1 と ID 2 を読んだ| 後
```

**Caption:** 読んだ商品は更新か追加になり、行は消えません。

**Formal spec**

[`app/src/crawl.rs:322-342`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L322-L342)

```rust
// TRUSTED: writes the changes with their statuses, works, prices and addresses in the snapshot's
// transaction, keeps the first-registered time, keeps a known work when the new one is
// empty, deletes nothing, notes the work
// listings the page names, logs how many statuses are unknown (also when zero), and returns true
// only after the commit was confirmed; false after a lost answer to COMMIT leaves the outcome
// unknown (shops/store.rs). Tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub async fn save_page(
    crawler: &mut Crawler,
    snapshot: Snapshot,
    page: &Page,
    changes: &Vec<Change>,
    statuses: &Vec<SaleStatus>,
    works: &Vec<Option<String>>,
) -> (committed: bool)
    requires
        what_is_saved_follows_the_rules(snapshot, *page, changes@, statuses@, works@),
    ensures
        // 販売ページは商品 ID ごとに、ある行は更新してない ID だけ追加し、名前が1〜200文字で ID が空でない商品だけを書き、削除しない
        the_page_save_was_recorded(old(crawler).steps(), final(crawler).steps(), committed),
```

[`domain/src/crawl.rs:117-125`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L117-L125)

```rust
/// ING-1: 販売ページは、商品 ID ごとに、ある行は更新し、ない ID だけ追加する。削除しない。
/// 名前が 1〜200 文字で ID が空でない商品だけを書き込む。
pub open spec fn offers_follow_the_ingest_rules(
    existing: Seq<MasterKey>,
    items: Seq<Listed>,
    changes: Seq<Change>,
) -> bool {
    changes_follow_the_import_rules(existing, records_of(items), amnibus_scopes(), changes)
}
```

[`domain/src/crawl.rs:127-130`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/domain/src/crawl.rs#L127-L130)

```rust
/// The records of the listed products, in order.
pub open spec fn records_of(items: Seq<Listed>) -> Seq<Record> {
    items.map_values(|item: Listed| item.record)
}
```

**Tests**

<details>
<summary>Scenario: 後の巡回は行を更新し、何も消さない</summary>

```gherkin
@integration @passed
Scenario: 後の巡回は行を更新し、何も消さない
  Given 保存済みの販売ページがある
  When  内容が変わった一覧を巡回する
  Then  同じ行が更新される
  And   行は削除されない
```

</details>

</details>

<details>
<summary>ページは、robots.txt が許すものだけを、30秒以上と Crawl-delay の長い方を空けて、1日の上限内で取得する</summary>

```mermaid
sequenceDiagram
  participant W as worker
  participant S as 通販サイト
  W->>S: robots.txt
  W->>S: 30秒以上あとに一覧の1ページ
```

**Caption:** 前の取得から30秒以上たつまで、次を送りません。

**Formal spec**

[`app/src/crawl.rs:231-243`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L231-L243)

```rust
// TRUSTED: returns a page only when robots.txt allows the address, the shop rested at least the
// crawler's interval (30 seconds in the worker, longer if robots.txt asks), the response arrived
// and every entry of its product list was read. A missing or unreadable list, or one unreadable
// entry, gives None; a well-formed empty list gives a page with no items (shops/client.rs,
// shops/amnibus.rs). The `ensures` states none of this. Tested against a stand-in shop in
// tests/crawl.rs.
#[verifier::external_body]
pub async fn fetch_page(crawler: &mut Crawler) -> (page: Option<Page>)
    ensures
        // ページは、robots.txt が許すものだけを、30秒以上と Crawl-delay の長い方を空けて、1日の上限内で取得する
        the_page_fetch_was_recorded(old(crawler).steps(), final(crawler).steps(), page),
```

**Tests**

<details>
<summary>Scenario: 禁止されたパスは取得しない</summary>

```gherkin
@integration @passed
Scenario: 禁止されたパスは取得しない
  Given robots.txt が一覧を禁止する
  When  巡回する
  Then  一覧へのリクエストは送られない
```

</details>

<details>
<summary>Scenario: 2つのクローラーでも間隔が守られる</summary>

```gherkin
@integration @passed
Scenario: 2つのクローラーでも間隔が守られる
  Given 同じ DB を使う2つのクローラー
  When  続けて巡回する
  Then  リクエストの間が設定した間隔以上空く
```

</details>

<details>
<summary>Scenario: 1日の上限を超えて取得しない</summary>

```gherkin
@integration @passed
Scenario: 1日の上限を超えて取得しない
  Given 今日の回数が上限に達している
  When  巡回する
  Then  リクエストは送られない
```

</details>

</details>

<details>
<summary>403、429、確認画面が返ったら、人が再開するまで取得しない</summary>

```mermaid
stateDiagram-v2
  state "巡回する" as A
  state "停止" as B
  A --> B: 403、429、確認画面
  B --> A: worker resume-crawl
```

**Caption:** 停止した巡回は、人が再開するまで動きません。

**Formal spec**

[`app/src/crawl.rs:231-243`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L231-L243)

```rust
// TRUSTED: returns a page only when robots.txt allows the address, the shop rested at least the
// crawler's interval (30 seconds in the worker, longer if robots.txt asks), the response arrived
// and every entry of its product list was read. A missing or unreadable list, or one unreadable
// entry, gives None; a well-formed empty list gives a page with no items (shops/client.rs,
// shops/amnibus.rs). The `ensures` states none of this. Tested against a stand-in shop in
// tests/crawl.rs.
#[verifier::external_body]
pub async fn fetch_page(crawler: &mut Crawler) -> (page: Option<Page>)
    ensures
        // 403、429、確認画面が返ったら、人が再開するまで取得しない
        the_page_fetch_was_recorded(old(crawler).steps(), final(crawler).steps(), page),
```

**Tests**

<details>
<summary>Scenario: 拒否のあとは、再開するまで取得しない</summary>

```gherkin
@integration @passed
Scenario: 拒否のあとは、再開するまで取得しない
  Given 代わりの通販サイトが拒否する
  When  続けて巡回する
  Then  停止が記録される
  And   再開するまでリクエストは送られない
```

</details>

</details>

<details>
<summary>1件でも読めない商品があるページは、何も保存しない</summary>

```mermaid
flowchart TD
  p["一覧のページ"] --> a{"全部の商品が読めた?"}
  a -->|いいえ| f["取得失敗。保存しない"]
  a -->|はい| g["保存の判断へ"]
```

**Caption:** 読めた分だけを保存することはしません。

**Formal spec**

[`app/src/crawl.rs:231-243`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L231-L243)

```rust
// TRUSTED: returns a page only when robots.txt allows the address, the shop rested at least the
// crawler's interval (30 seconds in the worker, longer if robots.txt asks), the response arrived
// and every entry of its product list was read. A missing or unreadable list, or one unreadable
// entry, gives None; a well-formed empty list gives a page with no items (shops/client.rs,
// shops/amnibus.rs). The `ensures` states none of this. Tested against a stand-in shop in
// tests/crawl.rs.
#[verifier::external_body]
pub async fn fetch_page(crawler: &mut Crawler) -> (page: Option<Page>)
    ensures
        // 1件でも読めない商品があるページは、何も保存しない
        the_page_fetch_was_recorded(old(crawler).steps(), final(crawler).steps(), page),
```

[`app/src/crawl.rs:263-269`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L263-L269)

```rust
// TRUSTED: copies the products read from the page, in order, each keyed by the scope "amnibus" and
// the site's product ID. Work labels are normalized as M1 normalizes work names (shops/amnibus.rs).
// Tested in tests/crawl.rs.
#[verifier::external_body]
pub fn listed_items(page: &Page) -> (items: Vec<Listed>)
    ensures
        are_the_items_of(items@, *page),
```

**Tests**

<details>
<summary>Scenario: ページの構造が変わって商品が読めない</summary>

```gherkin
@integration @passed
Scenario: ページの構造が変わって商品が読めない
  Given 作品の一覧のカードに、価格や状態がない
  When  巡回する
  Then  「取得失敗」を返す
  And   何も保存しない
```

</details>

</details>

<details>
<summary>保存は、価格と URL を書き、初回の登録日時と、作品が空のときに付いている作品を残す</summary>

```mermaid
flowchart LR
  n["新しい値(作品は空)"] --> r["保存済みの行"] --> a["価格は新しい値。登録日時と作品はそのまま"]
```

**Caption:** 作品が決まらなかった巡回は、前に付いた作品を消しません。

**Formal spec**

[`app/src/crawl.rs:322-342`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L322-L342)

```rust
// TRUSTED: writes the changes with their statuses, works, prices and addresses in the snapshot's
// transaction, keeps the first-registered time, keeps a known work when the new one is
// empty, deletes nothing, notes the work
// listings the page names, logs how many statuses are unknown (also when zero), and returns true
// only after the commit was confirmed; false after a lost answer to COMMIT leaves the outcome
// unknown (shops/store.rs). Tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub async fn save_page(
    crawler: &mut Crawler,
    snapshot: Snapshot,
    page: &Page,
    changes: &Vec<Change>,
    statuses: &Vec<SaleStatus>,
    works: &Vec<Option<String>>,
) -> (committed: bool)
    requires
        what_is_saved_follows_the_rules(snapshot, *page, changes@, statuses@, works@),
    ensures
        // 保存は、価格と URL を書き、初回の登録日時と、作品が空のときに付いている作品を残す
        the_page_save_was_recorded(old(crawler).steps(), final(crawler).steps(), committed),
```

[`app/src/crawl.rs:303-308`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L303-L308)

```rust
// TRUSTED: copies the snapshot's offer keys, with the scope "amnibus" and the site's product ID,
// as the listed products have them; tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub fn offer_keys(snapshot: &Snapshot) -> (keys: Vec<MasterKey>)
    ensures
        are_the_offers_of(keys@, *snapshot),
```

[`app/src/crawl.rs:313-317`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L313-L317)

```rust
// TRUSTED: copies the snapshot's work names; tested on PostgreSQL in tests/crawl.rs.
#[verifier::external_body]
pub fn work_names(snapshot: &Snapshot) -> (names: Vec<Record>)
    ensures
        are_the_work_names_of(names@, *snapshot),
```

**Tests**

<details>
<summary>Scenario: 新着の商品が状態と作品つきで保存される</summary>

```gherkin
@integration @passed
Scenario: 新着の商品が状態と作品つきで保存される
  Given 作品を登録した DB と、代わりの通販サイトの新着
  When  巡回する
  Then  商品、価格、状態、作品が保存される
```

</details>

<details>
<summary>Scenario: 後の巡回は初回の登録日時を残す</summary>

```gherkin
@integration @passed
Scenario: 後の巡回は初回の登録日時を残す
  Given 保存済みの販売ページがある
  When  もう一度巡回する
  Then  登録日時は変わらない
```

</details>

</details>

# Glossary

<details>
<summary>Glossary</summary>

Shared vocabulary for humans and agents.

## 巡回

**巡回**:
通販サイトの一覧を1ページ読んで保存すること。
_Avoid_: クロール1回

**販売ページ**:
1つのサイトの1つの商品のページ。(サイト、商品 ID)で1件です。
_Avoid_: オファー

**呼び名**:
サイトが商品に付けた作品分類の名前。
_Avoid_: 作品分類

## 仕様の名前

**the_crawl_outcome_reports_the_steps_that_ran**:
結果が、実行した外への操作と一致するという条件。

**the_steps_of_the_outcome**:
6通りの結果のそれぞれが表す操作の並び。

**what_is_saved_follows_the_rules**:
保存に渡せる値の条件。状態、作品、追加と更新の規則をすべて含む。

**statuses_follow_the_site_signs**:
全商品の状態が、サイトの表示から決まるという条件。

**works_follow_the_matching_rule**:
全商品の作品が、一致の規則で決まるという条件。

**the_site_sign_decides_the_status**:
1件の表示から状態が決まる規則(STAT-3)。

**amnibus_code_signals**:
新着の一覧のコードが表す手がかり。

**amnibus_label_signals**:
カードの表記が表す手がかり。

**the_only_matching_work_is_chosen**:
一致する作品が1つのときだけ付ける規則(WORK-1)。

**is_the_only_named_work**:
呼び名が指す作品がその1つだけであること。

**a_label_names_the_work**:
空でない呼び名が、作品の名前か別名と同じであること。

**offers_follow_the_ingest_rules**:
販売ページの追加と更新の規則(ING-1)。

**records_of**:
読んだ商品の ID と名前の並び。

**some_item_is_writable**:
保存できる商品が1件以上あること。

**amnibus_scopes**:
AMNIBUS の販売ページの区分。`amnibus` だけ。

**the_page_fetch_was_recorded**:
取得の結果が操作の記録に足されたこと。

**the_page_load_was_recorded**:
DB の読み込みの結果が操作の記録に足されたこと。

**the_page_save_was_recorded**:
保存の結果が操作の記録に足されたこと。

**the_offers_have_distinct_keys**:
読み出した販売ページのキーが重ならないこと。

**are_the_items_of**:
商品の並びが、そのページの商品であること。

**are_the_offers_of**:
キーの並びが、そのスナップショットの販売ページのキーであること。

**are_the_work_names_of**:
名前の並びが、そのスナップショットの作品名であること。

## Checking

**Invariant**:
どの場合にも成り立つべきコードの規則。**test** と、できる場合は **formal spec** で確かめます。
_Avoid_: property

**Test**:
**invariant** の具体例。
_Avoid_: SPOT

**Formal spec**:
コードに直接書いて、コードに対して証明する契約。

**Formal model**:
コードの代わりに検査する、モデル言語で書いた記述。この計画にはありません。

## Relationships

- 1回の **巡回** は、複数の **販売ページ** を追加か更新します。
- 1つの **呼び名** は、0件か1件の作品を指します。

## Flagged ambiguities

- 「成功」は、コミットできた結果だけを指します。

## Trusted Computing Base

**Crawler、Page、Snapshot** *(assumed)*:
中身は Verus から見えません。触れるのは下のアダプタだけです。 → [`app/src/crawl.rs:50-50`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L50-L50)

**fetch_page** *(assumed)*:
robots.txt が許すページだけを間隔を空けて取得し、一覧を全部読めたときだけページを返します。 → [`app/src/crawl.rs:238-238`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L238-L238)

**listed_items** *(assumed)*:
読んだ商品を順に写します。 → [`app/src/crawl.rs:267-267`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L267-L267)

**begin_crawl** *(assumed)*:
1つのトランザクションで読み、販売ページのキーは重なりません。 → [`app/src/crawl.rs:289-289`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L289-L289)

**offer_keys** *(assumed)*:
スナップショットのキーを写します。 → [`app/src/crawl.rs:306-306`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L306-L306)

**work_names** *(assumed)*:
スナップショットの作品名を写します。 → [`app/src/crawl.rs:315-315`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L315-L315)

**save_page** *(assumed)*:
値を書き、コミットを確かめてから成功を返します。 → [`app/src/crawl.rs:329-329`](https://github.com/blue-jam/rainbowshoes-v2/blob/fa7f976d99e67a1c863fefa715732382e9387c60/crates/app/src/crawl.rs#L329-L329)

</details>
