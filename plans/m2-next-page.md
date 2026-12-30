Status: draft

# M2: 次に読むページの選択

| Author(s) | Tags |
| --------- | ---- |
| blue_jam  | `crawler`, `amnibus`, `verus` |

# Summary

- **What it does:** 巡回のループが次に読むページを、新着の一覧、商品の詳細ページ、作品ごとの一覧の順で1つ選びます。
- **Entrypoints:**
  - `次のページの選択` → `choose_next_page`: DB の記録を読み、今読むページを1つ選びます.

[Research](../research/m2-details.md) · [Proof strategy](../research/m2-details.md#proof-strategy) · [巡回の計画](m2-crawler.md) · [詳細ページの計画](m2-details.md)

```mermaid
flowchart LR
  l["巡回のループ"] --> c["次のページの選択"]
  c --> a["新着の一覧"]
  c --> d["詳細の取得"]
  c --> w["作品の一覧"]
  c --> n["何も読まない"]
```

**Caption:** 選ばれる4通りです。巡回のループは、ここで選ばれたページだけを読みます。

**変わること:** 今の `store::next_target` の選び方を置き換えます。`worker crawl-arrivals`(手動の1回の取得)は、この選択を通りません。

**今の状態:** 実装し、`choose_next_page` と `next_read` の本体を証明しました。巡回のループ(`crawl_next`)と記録を読む SQL は証明の対象外で、テストで確かめます。

**影響:** robots.txt が詳細ページを禁じると、要求せずに試行を数えるので、全商品を諦めるまで作品の一覧は読みません。詳細ページが待っている間、作品ごとの一覧は読みません。作品の一覧の途中のページでも同じで、その間に一覧がずれると商品を取りこぼす可能性があります。

**保証しないこと**(テストで確かめる):

| 内容 | 扱い |
| --- | --- |
| 記録を読む SQL(選ぶ商品、1回だけ、再試行、日本時間の日、新着の1時間、作品の24時間) | テストで確かめる |
| ループが選ばれたページだけを読むことと、取得の部品と同じ上限を渡すこと | テストで確かめる |

## Decisions

- **独立レビューは未合格。** 2026-12-30、5回(上限)で両方の承認がそろいませんでした。5回目は Claude が承認、GPT(`gpt-6.2-sol`、この回だけ利用者が許可)が不承認です。Gemini は3回目で承認し、4回目は利用枠の超過で結論がありません。
- **未合格のまま計画書にする。** **Answer:** 2026-12-30、利用者「Aでいきましょう」。5回目の指摘のうち、直せるもの(作品の候補、コメント、日付の変わり目)を直し、残りは「証明せず、テストで確かめる」と書きます。直した版はレビューしていません。
- **優先順。** **Answer:** 2026-12-30、利用者「はい、その内容で仕様を書いてください」(新着、詳細、作品の順で、枠を共有)。
- **回数の上限。** **Answer:** 2026-12-30、利用者「5回で諦めることにして証明をやってほしい」。
- **仮定:** まだ試していない商品を先にし、次に新しい順。

# Entrypoints

## 1. `次のページの選択` → [`choose_next_page`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L405)

- **Description:** DB の記録を読み、今読むページを1つ選びます.

### Formal Spec

<details>
<summary>Formal spec</summary>

[`app/src/detail.rs:405-413`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L405-L413)

```rust
pub async fn choose_next_page(crawler: &mut Crawler, limit: u32) -> (next: NextPage)
    ensures
        // 記録を1回読み、停止と上限を守り、新着、詳細、作品の順で選び、読めなければ何も選ばない
        the_choice_follows_the_records(
            old(crawler).choice_reads(),
            final(crawler).choice_reads(),
            limit,
            next,
        ),
```

[`domain/src/detail.rs:165-169`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L165-L169)

```rust
pub fn next_read(day: ShopDay, limit: u32, detail_waiting: bool, work_waiting: bool) -> (next:
    NextRead)
    ensures
        // 停止中か上限なら読まず、新着、詳細、作品の順に読み、残りが新着の分だけなら新着だけを読む
        the_next_read_follows_the_priority(day, limit, detail_waiting, work_waiting, next),
```

[`app/src/detail.rs:382-393`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L382-L393)

```rust
// TRUSTED: reads whether the shop is stopped, today's requests and hour (JST), whether the new
// arrivals are due (no run of the new arrivals started within the hour, whatever its outcome; runs
// that read a product's page don't count), the product to read (no saved text, fewer than 5 tries,
// not tried today; untried ones first, then the newest), and the work's listing that is due (one
// under way first, then one not visited for 24 hours, the one visited longest ago first)
// (shops/store.rs). `None` when a query fails. The `ensures` states none of this; tests on
// PostgreSQL check it (tests/crawl.rs, tests/detail.rs).
#[verifier::external_body]
pub async fn read_waiting(crawler: &mut Crawler) -> (read: Option<Waiting>)
    ensures
        // 待っているページは、停止、今日の回数、新着の時刻、未保存の商品、作品の巡回の記録から読む
        the_records_were_read(old(crawler).choice_reads(), final(crawler).choice_reads(), read),
```

</details>

### Invariants

<details>
<summary>記録を1回読み、停止と上限を守り、新着、詳細、作品の順で選び、読めなければ何も選ばない</summary>

```mermaid
flowchart LR
  r["記録を1回読む"] -->|失敗| f["何も選ばない"]
  r --> p["優先順で1つ選ぶ"]
```

**Caption:** 記録を読めなければ、どのページも選びません。

**Formal spec**

[`app/src/detail.rs:405-413`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L405-L413)

```rust
pub async fn choose_next_page(crawler: &mut Crawler, limit: u32) -> (next: NextPage)
    ensures
        // 記録を1回読み、停止と上限を守り、新着、詳細、作品の順で選び、読めなければ何も選ばない
        the_choice_follows_the_records(
            old(crawler).choice_reads(),
            final(crawler).choice_reads(),
            limit,
            next,
        ),
```

[`app/src/detail.rs:368-380`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L368-L380)

```rust
/// CRAWL-4: 記録を1回読み、読めた内容から優先順で次のページを選ぶ。読めなければ何も選ばない。
pub open spec fn the_choice_follows_the_records(
    before: Seq<Option<Waiting>>,
    after: Seq<Option<Waiting>>,
    limit: u32,
    next: NextPage,
) -> bool {
    exists|read: Option<Waiting>|
        {
            &&& after == #[trigger] before.push(read)
            &&& the_page_chosen_follows(read, limit, next)
        }
}
```

[`app/src/detail.rs:337-357`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L337-L357)

```rust
/// The page chosen is the one the priority picks from what was read.
pub open spec fn the_page_chosen_follows(
    read: Option<Waiting>,
    limit: u32,
    next: NextPage,
) -> bool {
    match read {
        None => next == NextPage::ReadFailed,
        Some(waiting) => next == match the_next_read_of(
            waiting.day,
            limit,
            waiting.detail is Some,
            a_works_listing_waits(waiting.work),
        ) {
            NextRead::NewArrivals => NextPage::NewArrivals,
            NextRead::Detail => NextPage::Detail(waiting.detail->0),
            NextRead::Work => NextPage::Work(waiting.work->0),
            NextRead::Nothing => NextPage::Nothing,
        },
    }
}
```

[`app/src/detail.rs:332-335`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L332-L335)

```rust
/// A work's listing waits. The new arrivals named as a work's listing don't count.
pub open spec fn a_works_listing_waits(work: Option<Target>) -> bool {
    work is Some && work->0 is Work
}
```

[`app/src/detail.rs:359-366`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L359-L366)

```rust
/// The read was recorded with what it returned.
pub open spec fn the_records_were_read(
    before: Seq<Option<Waiting>>,
    after: Seq<Option<Waiting>>,
    read: Option<Waiting>,
) -> bool {
    after == before.push(read)
}
```

**Tests**

<details>
<summary>Scenario: 選ぶページは、待っていると読めたページ</summary>

```gherkin
@test @proved @spot_the_chosen_page_is_the_waiting_one
Scenario: 選ぶページは、待っていると読めたページ
  Given 待っている商品、作品、停止中などの記録
  When  選ばれるページを調べる
  Then  待っている商品や作品の一覧を選ぶ
  And   作品の候補が新着の一覧なら、何も選ばない
  And   停止中や上限0なら、何も選ばない
```

</details>

<details>
<summary>Scenario: 選択は1回の読み取りに従う</summary>

```gherkin
@test @proved @spot_the_choice_follows_one_reading
Scenario: 選択は1回の読み取りに従う
  Given 読み取りに失敗した記録
  When  選択の条件を調べる
  Then  「読めなかった」は合う
  And   読み取りなしは合わない
```

</details>

<details>
<summary>Scenario: 記録が読めないのにページは選ばない</summary>

```gherkin
@test @refuted @refute_a_page_is_chosen_unread
Scenario: 記録が読めないのにページは選ばない
  Given 読み取りの失敗
  When  新着を選ぶと主張する
  Then  Verus は主張を拒否する
```

</details>

</details>

<details>
<summary>停止中か上限なら読まず、新着、詳細、作品の順に読み、残りが新着の分だけなら新着だけを読む</summary>

```mermaid
flowchart TD
  s{"停止中か上限?"} -->|はい| n["何も読まない"]
  s -->|いいえ| a{"新着を1時間読んでいない?"}
  a -->|はい| A["新着"]
  a -->|いいえ| r{"新着の分を超える残りがある?"}
  r -->|いいえ| n
  r -->|はい| d{"詳細が待つ?"}
  d -->|はい| D["詳細"]
  d -->|いいえ| w["作品の一覧"]
```

**Caption:** 新着の分は、今日の残りの時間ごとに1回と、予備の2回です。

**Formal spec**

[`app/src/detail.rs:405-413`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L405-L413)

```rust
pub async fn choose_next_page(crawler: &mut Crawler, limit: u32) -> (next: NextPage)
    ensures
        the_choice_follows_the_records(
            old(crawler).choice_reads(),
            final(crawler).choice_reads(),
            limit,
            next,
        ),
```

[`domain/src/detail.rs:165-169`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L165-L169)

```rust
pub fn next_read(day: ShopDay, limit: u32, detail_waiting: bool, work_waiting: bool) -> (next:
    NextRead)
    ensures
        // 停止中か上限なら読まず、新着、詳細、作品の順に読み、残りが新着の分だけなら新着だけを読む
        the_next_read_follows_the_priority(day, limit, detail_waiting, work_waiting, next),
```

[`domain/src/detail.rs:106-116`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L106-L116)

```rust
/// CRAWL-4: 停止中か1日の上限に達したら何も読まない。新着の一覧、詳細ページ、作品ごとの
/// 一覧の順に読み、今日の残りが新着の一覧のための回数だけなら、ほかは読まない。
pub open spec fn the_next_read_follows_the_priority(
    day: ShopDay,
    limit: u32,
    detail_waiting: bool,
    work_waiting: bool,
    next: NextRead,
) -> bool {
    next == the_next_read_of(day, limit, detail_waiting, work_waiting)
}
```

[`domain/src/detail.rs:86-104`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L86-L104)

```rust
/// The page the priority picks.
pub open spec fn the_next_read_of(
    day: ShopDay,
    limit: u32,
    detail_waiting: bool,
    work_waiting: bool,
) -> NextRead {
    if day.stopped || day.requests >= limit {
        NextRead::Nothing
    } else if day.arrivals_due {
        NextRead::NewArrivals
    } else if there_is_room_for_others(day, limit) && detail_waiting {
        NextRead::Detail
    } else if there_is_room_for_others(day, limit) && work_waiting {
        NextRead::Work
    } else {
        NextRead::Nothing
    }
}
```

[`domain/src/detail.rs:81-84`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L81-L84)

```rust
/// Today's requests left exceed those kept for the new arrivals: one an hour and the spare.
pub open spec fn there_is_room_for_others(day: ShopDay, limit: u32) -> bool {
    day.requests < limit - (24 - day.hour) - spare_requests()
}
```

[`domain/src/detail.rs:63-66`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L63-L66)

```rust
/// The requests of the day kept back besides one for each hour left.
pub open spec fn spare_requests() -> int {
    2
}
```

[`domain/src/detail.rs:68-79`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L68-L79)

```rust
/// What the shop's records say at the moment of choosing.
#[derive(Clone, Copy)]
pub struct ShopDay {
    /// The shop refused, and no person has let the crawl run again.
    pub stopped: bool,
    /// The requests sent today (JST).
    pub requests: u32,
    /// The hour of the day (JST).
    pub hour: u32,
    /// The new arrivals have not been read for their interval.
    pub arrivals_due: bool,
}
```

**Tests**

<details>
<summary>Scenario: 新着、詳細、作品の順に読む</summary>

```gherkin
@test @proved @spot_the_order_of_reading
Scenario: 新着、詳細、作品の順に読む
  Given 新着の時刻、詳細、作品の待ちの組み合わせ
  When  次に読むものを調べる
  Then  新着、詳細、作品、何もなし、の順になる
```

</details>

<details>
<summary>Scenario: 新着の分の回数は残す</summary>

```gherkin
@test @proved @spot_the_new_arrivals_keep_their_requests
Scenario: 新着の分の回数は残す
  Given 0時で、今日973回と974回を使った状態
  When  次に読むものを調べる
  Then  973回なら詳細を読む
  And   974回なら新着のほかは読まない
  And   23時には974回でも詳細を読む
```

</details>

<details>
<summary>Scenario: 停止中と上限では読まない</summary>

```gherkin
@test @proved @spot_a_stopped_or_used_up_shop_is_not_read
Scenario: 停止中と上限では読まない
  Given 停止中の状態と、1000回使った状態
  When  次に読むものを調べる
  Then  何も読まない
  And   999回なら新着を読む
```

</details>

<details>
<summary>Scenario: 詳細が待つ間は作品を読まない</summary>

```gherkin
@test @refuted @refute_work_before_detail
Scenario: 詳細が待つ間は作品を読まない
  Given 詳細と作品が待つ状態
  When  作品を読むと主張する
  Then  Verus は主張を拒否する
```

</details>

</details>

<details>
<summary>待っているページは、停止、今日の回数、新着の時刻、未保存の商品、作品の巡回の記録から読む</summary>

```mermaid
flowchart LR
  db["DB"] --> d["停止と今日の回数"]
  db --> a["新着の時刻"]
  db --> p["未保存で今日試していない商品"]
  db --> w["作品の一覧"]
```

**Caption:** 読み取りの SQL は信頼する部分です。テストで確かめます。

**Formal spec**

[`app/src/detail.rs:382-393`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L382-L393)

```rust
// TRUSTED: reads whether the shop is stopped, today's requests and hour (JST), whether the new
// arrivals are due (no run of the new arrivals started within the hour, whatever its outcome; runs
// that read a product's page don't count), the product to read (no saved text, fewer than 5 tries,
// not tried today; untried ones first, then the newest), and the work's listing that is due (one
// under way first, then one not visited for 24 hours, the one visited longest ago first)
// (shops/store.rs). `None` when a query fails. The `ensures` states none of this; tests on
// PostgreSQL check it (tests/crawl.rs, tests/detail.rs).
#[verifier::external_body]
pub async fn read_waiting(crawler: &mut Crawler) -> (read: Option<Waiting>)
    ensures
        // 待っているページは、停止、今日の回数、新着の時刻、未保存の商品、作品の巡回の記録から読む
        the_records_were_read(old(crawler).choice_reads(), final(crawler).choice_reads(), read),
```

[`app/src/detail.rs:359-366`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L359-L366)

```rust
/// The read was recorded with what it returned.
pub open spec fn the_records_were_read(
    before: Seq<Option<Waiting>>,
    after: Seq<Option<Waiting>>,
    read: Option<Waiting>,
) -> bool {
    after == before.push(read)
}
```

**Tests**

<details>
<summary>Scenario: 5回失敗した商品は選ばず、戻すと選ぶ</summary>

```gherkin
@integration @passed
Scenario: 5回失敗した商品は選ばず、戻すと選ぶ
  Given 4回失敗した商品と、5回失敗した商品
  When  次の商品を読み、その後 `worker retry-details` を実行する
  Then  4回の商品は選び、5回の商品は選ばない
  And   戻した後は5回の商品も選ぶ
```

</details>

<details>
<summary>Scenario: 失敗した商品は翌日以降に試し、まだ試していない商品を先にする</summary>

```gherkin
@integration @passed
Scenario: 失敗した商品は翌日以降に試し、まだ試していない商品を先にする
  Given 昨日失敗した商品、まだ試していない商品、今日失敗した商品
  When  次の商品を読む
  Then  まだ試していない商品を新しい順に選ぶ
  And   次に昨日失敗した商品を選ぶ
  And   今日失敗した商品は選ばない
```

</details>

<details>
<summary>Scenario: 詳細の実行は、新着を読んだことにしない</summary>

```gherkin
@integration @passed
Scenario: 詳細の実行は、新着を読んだことにしない
  Given 1時間以内に詳細だけを読んだ DB
  When  次のページを選ぶ
  Then  新着の一覧を選ぶ
```

</details>

<details>
<summary>Scenario: worker は選ばれたページだけを読み、取得の部品と同じ上限を渡す</summary>

```gherkin
@integration @passed
Scenario: worker は選ばれたページだけを読み、取得の部品と同じ上限を渡す
  Given 代わりの通販サイトと DB
  When  巡回のループを1回進める
  Then  選ばれたページだけを要求する
  And   上限に達したら何も要求しない
```

</details>

</details>

# Glossary

<details>
<summary>Glossary</summary>

Shared vocabulary for humans and agents.

## 巡回

**次のページの選択**:
今読むページを1つ決めること。
_Avoid_: スケジューリング

**諦めた商品**:
5回読めなかった商品。戻すまで読まない。
_Avoid_: 失敗商品

**新着の分**:
今日の残りの時間ごとに1回と予備の2回。
_Avoid_: 予約枠

**the_choice_follows_the_records**:
記録を1回読み、その内容に従って選ぶという条件。

**the_page_chosen_follows**:
読んだ内容から選ぶページ。

**a_works_listing_waits**:
作品の一覧が待っていること。

**the_records_were_read**:
読み取りが記録に足されたこと。

**the_next_read_follows_the_priority**:
次に読むものが優先順に従うこと。

**the_next_read_of**:
優先順が選ぶもの。

**there_is_room_for_others**:
新着の分を超える残りがあること。

**spare_requests**:
予備の回数。2回。

**ShopDay**:
選ぶ時点の停止、回数、時、新着の要否。

## Checking

**Invariant**:
どの場合にも成り立つべきコードの規則。
_Avoid_: property

**Test**:
**invariant** の具体例。
_Avoid_: SPOT

**Formal spec**:
コードに直接書いて、コードに対して証明する契約。

**Formal model**:
コードの代わりに検査する、モデル言語で書いた記述。この計画にはありません。

## Relationships

- **次のページの選択** が商品を選び、**詳細の取得** がその商品のページを読みます。

## Flagged ambiguities

- 「成功」は、コミットできた結果だけを指します。

## Trusted Computing Base

**read_waiting** *(assumed)*:
DB から、停止、回数、待っているページを読みます。 → [`read_waiting`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L390)

</details>
