Status: draft

# M2: 商品の詳細ページを読む

| Author(s) | Tags |
| --------- | ---- |
| blue_jam  | `crawler`, `amnibus`, `verus` |

# Summary

- **What it does:** 商品の詳細ページを読み、説明の本文、仕様、特典を1つの文章として保存します。画像は取得しません。
- **Entrypoints:**
  - `詳細の取得` → `crawl_detail`: 頼まれた商品の詳細ページを読み、その商品の文章を保存します.

[Research](../research/m2-details.md) · [Proof strategy](../research/m2-details.md#proof-strategy) · [巡回の計画](m2-crawler.md) · [次のページの選択の計画](m2-next-page.md)

```mermaid
flowchart LR
  w["worker"] --> c["次のページを選ぶ"] --> d["詳細の取得"]
  d --> f["取得"] --> k{"同じ商品?\n使える文章?"}
  k -->|はい| s["保存"] --> ok["成功"]
  k -->|いいえ| n["保存しない"]
```

**Caption:** worker が選んだ商品を読みます。矢印は処理の順で、保存するのは「成功」の道だけです。

**保存するもの:** 商品ページの説明の欄の文章全体です。本文、仕様、特典、注意書きを含みます。

**読むタイミング:** 商品ごとに、保存できるまで読みます。失敗した商品は翌日以降にもう一度試し、5回読めなければ諦めます。諦めた商品は `worker retry-details` で戻せます。

**今の状態:** 実装し、`can_save_text`、`next_read`、`crawl_detail`、`choose_next_page` の本体を証明しました。敵対的な確認は4回目で重大な指摘がなくなりました。確認したのは、作者と同じモデル(Claude Sonnet 5.6)の別のエージェント1つです。

**前提:** 呼び出し側(`run_detail`、証明の対象外)が、順番を待ってから試した記録を付け、取得します。

**保証しないこと**(証明せず、テストで確かめるか、確かめない):

| 内容 | 扱い |
| --- | --- |
| 試した回数と日の記録と取り消し(呼び出し側)。取得の前に付け、ページを頼んだ後で日を付け直し、送らなかったら両方を戻す | テストで確かめる |
| 記録の前に worker が落ちた場合 | 同じ商品をもう一度読むことがある |
| 記録の後、取得の前に worker が落ちた場合や、手動の `crawl-arrivals` が順番を取った場合 | 送っていなくても1回と数えることがある |
| worker が2つ同時に動く場合(デプロイの重なりなど) | 同じ商品を同じ日に2回読むことがある |
| `Crawl-delay` が24時間以上の場合 | 順番待ちが終わらず、巡回が進まないことがある |
| 順番を待つ間に新着の時刻が来た場合 | 選び直さず、詳細1件を先に読む |
| 壊れた HTML(閉じていない `div` など) | 欄の外まで読むか、途中で終わることがある |
| 欄の中の `svg` の `title`、`object` の代わりの文章、`pre` の改行、`center` や `option` の区切り | ブラウザの見え方とずれることがある。実在のページにあるかは未確認 |
| 間隔、上限、拒否での停止、404 の後の待ち(既存の取得の部品) | テストで確かめる |
| 読んだ文章の中身と、保存の SQL | テストで確かめる |
| コミットの応答が失われた場合 | 「保存失敗」でも保存されていることがある |
| ほかの商品のページの作り | 観察は1商品だけ。最初の数十件を人が確かめる |

## Decisions

- **独立レビューは未合格。** 2026-12-30、5回(上限)で両方の承認がそろいませんでした。5回目は Claude が承認、GPT(`gpt-6.2-sol`、この回だけ利用者が許可)が不承認です。Gemini は3回目で承認し、4回目は利用枠の超過で結論がありません。
- **未合格のまま計画書にする。** **Answer:** 2026-12-30、利用者「Aでいきましょう」。5回目の指摘のうち、直せるもの(作品の候補、コメント、日付の変わり目)を直し、残りは「証明せず、テストで確かめる」と書きます。直した版はレビューしていません。
- **仕様の範囲。** **Answer:** 2026-12-30、利用者「はい、その内容で仕様を書いてください」(文章を保存、画像は取らない、1回だけ読み失敗は翌日以降、枠を共有し新着・詳細・作品の順、PR は分ける)。
- **意図の確認と回数の上限。** **Answer:** 2026-12-30、利用者「5回で諦めることにして証明をやってほしい」。5回読めなかった商品は、それ以上読みません。諦めた商品は `worker retry-details` で戻せます。
- **証明の指示。** 独立レビューが未合格のため状態は draft ですが、利用者は未合格を知ったうえで証明を指示しました(同じ回答)。
- **仕様の承認と確認の方法。** **Answer:** 2026-12-30、利用者が2つの仕様を承認し、証明を指示しました。進め方は [検証の進め方](../docs/verification.md) を優先します(敵対的な確認は同じモデルの別のエージェント1つ、進行の記録はしない)。

# Entrypoints

## 1. `詳細の取得` → [`crawl_detail`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L252)

- **Description:** 頼まれた商品の詳細ページを読み、その商品の文章を保存します.

### Formal Spec

<details>
<summary>Formal spec</summary>

[`app/src/detail.rs:252-262`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L252-L262)

```rust
pub async fn crawl_detail(crawler: &mut Crawler, product_id: &str) -> (outcome: DetailOutcome)
    ensures
        // ページを読めないか、別の商品のページなら、何も保存しない
        // 文章が空白だけか、NUL を含むか、2万字超なら、何も保存しない
        // 保存は頼んだ商品にそのページの文章で1回だけ呼び、「成功」はコミットできたときだけ返す
        the_detail_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
        ),
```

[`domain/src/detail.rs:130-133`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L130-L133)

```rust
pub fn can_save_text(id: &str, text: &str) -> (answer: bool)
    ensures
        // 文章が空白だけか、NUL を含むか、2万字超なら、何も保存しない
        the_answer_says_whether_the_text_can_be_saved(answer, id@, text@),
```

[`app/src/detail.rs:148-168`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L148-L168)

```rust
// TRUSTED: asks for the page of this product only when the ID is digits, robots.txt allows the
// address, the shop's interval (30 seconds, or a longer Crawl-delay) has passed and the day's limit
// allows; asks for no image, follows no redirect and does not retry. A 404 or another failed answer
// makes the shop wait; a refusal, or an unreadable page that asks for a person, stops the crawl. It
// returns a page only when the response arrived, the page names its product's digits in `og:url`
// and holds the block of the description. The text is that whole block but the company's, with the
// notes, one line to each block element (shops/amnibus.rs). On `None` the client's `deferred` is
// true when the reading ended before the page itself was asked for (robots.txt could not be read,
// no turn could be claimed, the day's limit or a stop). It is false for a path robots.txt forbids
// and for an ID that is not digits, whatever it was before, so those count as tries. The `ensures`
// states none of this; tests against a stand-in shop check it (tests/detail.rs).
#[verifier::external_body]
pub async fn fetch_detail(crawler: &mut Crawler, product_id: &str) -> (page: Option<DetailPage>)
    ensures
        // ページは一覧と同じ約束で取得し、説明の欄の文章全体を読み、欄がなければ読めなかったことにする
        the_detail_fetch_was_recorded(
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
            page,
        ),
```

[`app/src/detail.rs:212-232`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L212-L232)

```rust
// TRUSTED: writes the page's text to the one `amnibus` offer of this product that has no text yet,
// and changes no other column (shops/store.rs). The caller records the try and its day before the
// fetch, sets the day again after a page that was asked for (a turn may come after midnight), and
// takes both back when `deferred` (crawl.rs, `run_detail`). It returns true only when exactly that
// row was written and the commit was confirmed. After a lost answer to COMMIT the text may be saved
// although it returns false. The `ensures` states none of this; tests on PostgreSQL check it
// (tests/detail.rs).
#[verifier::external_body]
pub async fn save_detail(crawler: &mut Crawler, product_id: &str, page: &DetailPage) -> (committed:
    bool)
    requires
        the_page_is_ready_to_save(product_id@, page.product(), page.text()),
    ensures
        // 保存は、その商品の1件だけに文章を書き、ほかの項目を変えない
        the_detail_save_was_recorded(
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
            page.text(),
            committed,
        ),
```

</details>

### Invariants

<details>
<summary>ページを読めないか、別の商品のページなら、何も保存しない</summary>

```mermaid
flowchart TD
  a{"ページを読めた?"} -->|いいえ| f["取得失敗。保存しない"]
  a -->|はい| b{"頼んだ商品のページ?"}
  b -->|いいえ| o["別の商品。保存しない"]
  b -->|はい| n["文章を確かめる"]
```

**Caption:** 保存に進むのは、頼んだ商品のページを読めたときだけです。

**Formal spec**

[`app/src/detail.rs:252-262`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L252-L262)

```rust
pub async fn crawl_detail(crawler: &mut Crawler, product_id: &str) -> (outcome: DetailOutcome)
    ensures
        // ページを読めないか、別の商品のページなら、何も保存しない
        the_detail_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
        ),
```

[`app/src/detail.rs:84-97`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L84-L97)

```rust
/// CRAWL-2: ページを読めないか、別の商品のページか、文章を保存できなければ何も保存しない。
/// 保存は頼んだ商品にそのページの文章で1回だけ呼び、コミットできたときだけ「成功」を返す。
pub open spec fn the_detail_outcome_reports_the_steps_that_ran(
    outcome: DetailOutcome,
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    asked: Seq<char>,
) -> bool {
    exists|ran: Seq<DetailStep>|
        {
            &&& after == #[trigger] (before + ran)
            &&& the_detail_steps_of_the_outcome(outcome, ran, asked)
        }
}
```

[`app/src/detail.rs:57-82`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L57-L82)

```rust
/// The outside steps each outcome stands for, `asked` being the product whose page was wanted.
pub open spec fn the_detail_steps_of_the_outcome(
    outcome: DetailOutcome,
    ran: Seq<DetailStep>,
    asked: Seq<char>,
) -> bool {
    match outcome {
        DetailOutcome::FetchFailed => ran == seq![DetailStep::Fetched(asked, None)],
        DetailOutcome::OtherProduct => exists|shown: Seq<char>, text: Seq<char>|
            shown != asked && ran == #[trigger] seq![DetailStep::Fetched(asked, Some((shown, text)))],
        DetailOutcome::Unusable => exists|text: Seq<char>|
            !the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
            ],
        DetailOutcome::SaveFailed => exists|text: Seq<char>|
            the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, false),
            ],
        DetailOutcome::Committed => exists|text: Seq<char>|
            the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, true),
            ],
    }
}
```

**Tests**

<details>
<summary>Scenario: 読めなかったページは、成功にならない</summary>

```gherkin
@test @proved @spot_an_unread_page_is_not_a_success
Scenario: 読めなかったページは、成功にならない
  Given 取得に失敗した操作の記録
  When  その記録に合う結果を調べる
  Then  「取得失敗」は合う
  And   「成功」は合わない
```

</details>

<details>
<summary>Scenario: 別の商品のページは、保存に渡せない</summary>

```gherkin
@test @proved @spot_another_products_page_is_not_saved
Scenario: 別の商品のページは、保存に渡せない
  Given 商品1を頼んで、商品2のページが返る
  When  保存の前提を調べる
  Then  前提は満たされない
  And   結果は「別の商品」
```

</details>

<details>
<summary>Scenario: 読めなかったページを保存した記録は、取得失敗にならない</summary>

```gherkin
@test @refuted @refute_unread_page_is_saved
Scenario: 読めなかったページを保存した記録は、取得失敗にならない
  Given 取得に失敗して、保存した操作の記録
  When  それを「取得失敗」だと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 別の商品のページは、保存の前提を満たさない</summary>

```gherkin
@test @refuted @refute_other_products_page_is_saved
Scenario: 別の商品のページは、保存の前提を満たさない
  Given 商品1を頼んで、商品2のページが返る
  When  保存できると主張する
  Then  Verus は主張を拒否する
```

</details>

</details>

<details>
<summary>文章が空白だけか、NUL を含むか、2万字超なら、何も保存しない</summary>

```mermaid
flowchart TD
  t["説明の欄の文章"] --> a{"空白でない文字がある?\nNUL がない?\n2万字以下?"}
  a -->|はい| s["保存する"]
  a -->|いいえ| u["使えない文章。保存しない"]
```

**Caption:** 空白の判定は Unicode の White_Space です。ゼロ幅の文字だけの文章は保存されます。

**Formal spec**

[`app/src/detail.rs:252-262`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L252-L262)

```rust
pub async fn crawl_detail(crawler: &mut Crawler, product_id: &str) -> (outcome: DetailOutcome)
    ensures
        // 文章が空白だけか、NUL を含むか、2万字超なら、何も保存しない
        the_detail_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
        ),
```

[`domain/src/detail.rs:130-133`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L130-L133)

```rust
pub fn can_save_text(id: &str, text: &str) -> (answer: bool)
    ensures
        // 文章が空白だけか、NUL を含むか、2万字超なら、何も保存しない
        the_answer_says_whether_the_text_can_be_saved(answer, id@, text@),
```

[`domain/src/detail.rs:45-52`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L45-L52)

```rust
/// The answer says whether the text can be saved.
pub open spec fn the_answer_says_whether_the_text_can_be_saved(
    answer: bool,
    id: Seq<char>,
    text: Seq<char>,
) -> bool {
    answer == the_text_can_be_saved(id, text)
}
```

[`domain/src/detail.rs:37-43`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L37-L43)

```rust
/// CRAWL-3: 商品 ID があり、文章が2万字以下で、空白でない文字を含み、NUL を含まなければ保存できる。
pub open spec fn the_text_can_be_saved(id: Seq<char>, text: Seq<char>) -> bool {
    &&& id.len() >= 1
    &&& text.len() <= longest_text()
    &&& has_something_to_read(text)
    &&& holds_no_nul(text)
}
```

[`domain/src/detail.rs:7-10`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L7-L10)

```rust
/// The longest text about a product that is saved, in characters.
pub open spec fn longest_text() -> nat {
    20_000
}
```

[`domain/src/detail.rs:12-25`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L12-L25)

```rust
/// Unicode's White_Space. Other characters that show nothing count as text.
pub open spec fn is_blank(c: char) -> bool {
    ||| '\u{9}' <= c <= '\u{d}'
    ||| c == ' '
    ||| c == '\u{85}'
    ||| c == '\u{a0}'
    ||| c == '\u{1680}'
    ||| '\u{2000}' <= c <= '\u{200a}'
    ||| c == '\u{2028}'
    ||| c == '\u{2029}'
    ||| c == '\u{202f}'
    ||| c == '\u{205f}'
    ||| c == '\u{3000}'
}
```

[`domain/src/detail.rs:27-30`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L27-L30)

```rust
/// Some character of the text is not blank.
pub open spec fn has_something_to_read(text: Seq<char>) -> bool {
    exists|i: int| 0 <= i < text.len() && !is_blank(#[trigger] text[i])
}
```

[`domain/src/detail.rs:32-35`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/domain/src/detail.rs#L32-L35)

```rust
/// The text holds no NUL, which the database can't store.
pub open spec fn holds_no_nul(text: Seq<char>) -> bool {
    forall|i: int| 0 <= i < text.len() ==> #[trigger] text[i] != '\0'
}
```

**Tests**

<details>
<summary>Scenario: 1文字から2万字まで保存できる</summary>

```gherkin
@test @proved @spot_the_lengths_that_can_be_saved
Scenario: 1文字から2万字まで保存できる
  Given 0、1、20000、20001文字の文章と、空の商品 ID
  When  保存できるか調べる
  Then  1文字と20000文字は保存できる
  And   0文字、20001文字、空の ID は保存できない
```

</details>

<details>
<summary>Scenario: 空白だけの文章と NUL を含む文章は保存できない</summary>

```gherkin
@test @proved @spot_a_blank_text_is_not_saved
Scenario: 空白だけの文章と NUL を含む文章は保存できない
  Given 改行だけ、空白だけ、NUL 入りの文章
  When  保存できるか調べる
  Then  どれも保存できない
  And   改行に挟まれた「a」は保存できる
```

</details>

<details>
<summary>Scenario: 空の文章は「使えない」になる</summary>

```gherkin
@test @proved @spot_an_empty_text_is_unusable
Scenario: 空の文章は「使えない」になる
  Given 頼んだ商品のページで、文章が空
  When  合う結果を調べる
  Then  保存の前提は満たされない
  And   「使えない文章」が合う
```

</details>

</details>

<details>
<summary>保存は頼んだ商品にそのページの文章で1回だけ呼び、「成功」はコミットできたときだけ返す</summary>

```mermaid
flowchart LR
  s["保存を1回"] -->|コミット成功| ok["成功"]
  s -->|失敗| sf["保存失敗"]
```

**Caption:** 「成功」になる道は、コミットに成功した道だけです。

**Formal spec**

[`app/src/detail.rs:252-262`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L252-L262)

```rust
pub async fn crawl_detail(crawler: &mut Crawler, product_id: &str) -> (outcome: DetailOutcome)
    ensures
        // 保存は頼んだ商品にそのページの文章で1回だけ呼び、「成功」はコミットできたときだけ返す
        the_detail_outcome_reports_the_steps_that_ran(
            outcome,
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
        ),
```

[`app/src/detail.rs:84-97`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L84-L97)

```rust
/// CRAWL-2: ページを読めないか、別の商品のページか、文章を保存できなければ何も保存しない。
/// 保存は頼んだ商品にそのページの文章で1回だけ呼び、コミットできたときだけ「成功」を返す。
pub open spec fn the_detail_outcome_reports_the_steps_that_ran(
    outcome: DetailOutcome,
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    asked: Seq<char>,
) -> bool {
    exists|ran: Seq<DetailStep>|
        {
            &&& after == #[trigger] (before + ran)
            &&& the_detail_steps_of_the_outcome(outcome, ran, asked)
        }
}
```

[`app/src/detail.rs:57-82`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L57-L82)

```rust
/// The outside steps each outcome stands for, `asked` being the product whose page was wanted.
pub open spec fn the_detail_steps_of_the_outcome(
    outcome: DetailOutcome,
    ran: Seq<DetailStep>,
    asked: Seq<char>,
) -> bool {
    match outcome {
        DetailOutcome::FetchFailed => ran == seq![DetailStep::Fetched(asked, None)],
        DetailOutcome::OtherProduct => exists|shown: Seq<char>, text: Seq<char>|
            shown != asked && ran == #[trigger] seq![DetailStep::Fetched(asked, Some((shown, text)))],
        DetailOutcome::Unusable => exists|text: Seq<char>|
            !the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
            ],
        DetailOutcome::SaveFailed => exists|text: Seq<char>|
            the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, false),
            ],
        DetailOutcome::Committed => exists|text: Seq<char>|
            the_text_can_be_saved(asked, text) && ran == #[trigger] seq![
                DetailStep::Fetched(asked, Some((asked, text))),
                DetailStep::Saved(asked, text, true),
            ],
    }
}
```

[`app/src/detail.rs:99-107`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L99-L107)

```rust
/// The page shows the product asked for, and its text can be saved.
pub open spec fn the_page_is_ready_to_save(
    asked: Seq<char>,
    shown: Seq<char>,
    text: Seq<char>,
) -> bool {
    &&& shown == asked
    &&& the_text_can_be_saved(asked, text)
}
```

**Tests**

<details>
<summary>Scenario: コミットに失敗した保存は、成功にならない</summary>

```gherkin
@test @proved @spot_only_a_commit_is_a_success
Scenario: コミットに失敗した保存は、成功にならない
  Given 保存に失敗した操作の記録と、成功した記録
  When  合う結果を調べる
  Then  失敗の記録は「保存失敗」に合い、「成功」に合わない
  And   成功の記録は「成功」に合う
```

</details>

<details>
<summary>Scenario: 結果は、自分のページの記録にだけ合う</summary>

```gherkin
@test @proved @spot_an_outcome_matches_only_its_own_page
Scenario: 結果は、自分のページの記録にだけ合う
  Given 頼んだ商品の、保存できる文章のページと、空の文章を書いた記録
  When  合わない結果を調べる
  Then  「別の商品」と「使えない文章」は合わない
  And   空の文章を書いた記録は「成功」にも「保存失敗」にもならない
```

</details>

<details>
<summary>Scenario: 外への操作は記録され、写した値はページの値と同じになる</summary>

```gherkin
@test @proved @spot_the_steps_are_recorded
Scenario: 外への操作は記録され、写した値はページの値と同じになる
  Given 空の操作の記録
  When  取得と保存を1つずつ足す
  Then  足した記録は各操作の条件を満たす
  And   写した ID と文章はページのものと言える
```

</details>

<details>
<summary>Scenario: 失敗した保存は成功ではない</summary>

```gherkin
@test @refuted @refute_failed_commit_is_a_success
Scenario: 失敗した保存は成功ではない
  Given コミットに失敗した操作の記録
  When  「成功」だと主張する
  Then  Verus は主張を拒否する
```

</details>

</details>

<details>
<summary>ページは一覧と同じ約束で取得し、説明の欄の文章全体を読み、欄がなければ読めなかったことにする</summary>

```mermaid
flowchart LR
  r["robots.txt と間隔と上限"] --> g["ページを取得"] --> d{"説明の欄と商品 ID がある?"}
  d -->|はい| p["ページを返す"]
  d -->|いいえ| n["読めなかった"]
```

**Caption:** この約束は信頼する部分です。`ensures` は操作の記録だけを述べ、中身はテストで確かめます。

**Formal spec**

[`app/src/detail.rs:148-168`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L148-L168)

```rust
// TRUSTED: asks for the page of this product only when the ID is digits, robots.txt allows the
// address, the shop's interval (30 seconds, or a longer Crawl-delay) has passed and the day's limit
// allows; asks for no image, follows no redirect and does not retry. A 404 or another failed answer
// makes the shop wait; a refusal, or an unreadable page that asks for a person, stops the crawl. It
// returns a page only when the response arrived, the page names its product's digits in `og:url`
// and holds the block of the description. The text is that whole block but the company's, with the
// notes, one line to each block element (shops/amnibus.rs). On `None` the client's `deferred` is
// true when the reading ended before the page itself was asked for (robots.txt could not be read,
// no turn could be claimed, the day's limit or a stop). It is false for a path robots.txt forbids
// and for an ID that is not digits, whatever it was before, so those count as tries. The `ensures`
// states none of this; tests against a stand-in shop check it (tests/detail.rs).
#[verifier::external_body]
pub async fn fetch_detail(crawler: &mut Crawler, product_id: &str) -> (page: Option<DetailPage>)
    ensures
        // ページは一覧と同じ約束で取得し、説明の欄の文章全体を読み、欄がなければ読めなかったことにする
        the_detail_fetch_was_recorded(
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
            page,
        ),
```

[`app/src/detail.rs:109-125`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L109-L125)

```rust
/// The fetch was recorded with the product asked for and what the page shows.
pub open spec fn the_detail_fetch_was_recorded(
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    asked: Seq<char>,
    page: Option<DetailPage>,
) -> bool {
    after == before.push(
        DetailStep::Fetched(
            asked,
            match page {
                Some(p) => Some((p.product(), p.text())),
                None => None,
            },
        ),
    )
}
```

**Tests**

<details>
<summary>Scenario: 説明の欄を、会社のロゴを除いて全部読む</summary>

```gherkin
@integration @passed
Scenario: 説明の欄を、会社のロゴを除いて全部読む
  Given 本文、仕様、特典、注意書きを持つ自作の詳細ページ
  When  代わりの通販サイトから読む
  Then  4つすべての文章が、ブロックごとの行になる
  And   ロゴの欄の文章は入らない
```

</details>

<details>
<summary>Scenario: 欄のないページ、404、確認画面は保存しない</summary>

```gherkin
@integration @passed
Scenario: 欄のないページ、404、確認画面は保存しない
  Given 欄のないページ、404、確認画面を返す代わりの通販サイト
  When  詳細を読む
  Then  何も保存しない
  And   404 の後は間隔を延ばし、確認画面の後は巡回を止める
```

</details>

<details>
<summary>Scenario: 送っていないのは、試した回数に入れない</summary>

```gherkin
@integration @passed
Scenario: 送っていないのは、試した回数に入れない
  Given 上限に達した状態と、robots.txt が禁じる状態
  When  詳細を読む
  Then  上限のときは `deferred` が真
  And   robots.txt の禁止と、数字でない ID は偽
```

</details>

</details>

<details>
<summary>保存は、その商品の1件だけに文章を書き、ほかの項目を変えない</summary>

```mermaid
flowchart LR
  s["save_detail"] --> o["その商品の amnibus の1件\nまだ文章がない行"] --> c{"コミットを確認?"}
  c -->|はい| t["true"]
  c -->|いいえ| f["false"]
```

**Caption:** コミットの応答が失われた場合は、false でも保存されていることがあります。

**Formal spec**

[`app/src/detail.rs:212-232`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L212-L232)

```rust
// TRUSTED: writes the page's text to the one `amnibus` offer of this product that has no text yet,
// and changes no other column (shops/store.rs). The caller records the try and its day before the
// fetch, sets the day again after a page that was asked for (a turn may come after midnight), and
// takes both back when `deferred` (crawl.rs, `run_detail`). It returns true only when exactly that
// row was written and the commit was confirmed. After a lost answer to COMMIT the text may be saved
// although it returns false. The `ensures` states none of this; tests on PostgreSQL check it
// (tests/detail.rs).
#[verifier::external_body]
pub async fn save_detail(crawler: &mut Crawler, product_id: &str, page: &DetailPage) -> (committed:
    bool)
    requires
        the_page_is_ready_to_save(product_id@, page.product(), page.text()),
    ensures
        // 保存は、その商品の1件だけに文章を書き、ほかの項目を変えない
        the_detail_save_was_recorded(
            old(crawler).detail_steps(),
            final(crawler).detail_steps(),
            product_id@,
            page.text(),
            committed,
        ),
```

[`app/src/detail.rs:127-136`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L127-L136)

```rust
/// The save was recorded with what it wrote and whether it was committed.
pub open spec fn the_detail_save_was_recorded(
    before: Seq<DetailStep>,
    after: Seq<DetailStep>,
    asked: Seq<char>,
    text: Seq<char>,
    ok: bool,
) -> bool {
    after == before.push(DetailStep::Saved(asked, text, ok))
}
```

**Tests**

<details>
<summary>Scenario: 保存は1件の文章だけを変える</summary>

```gherkin
@integration @passed
Scenario: 保存は1件の文章だけを変える
  Given 2つの販売ページを持つ DB
  When  片方の詳細を保存する
  Then  その行の文章だけが変わる
  And   価格、URL、状態、登録日時は変わらない
  And   文章がある行は上書きせず false を返す
```

</details>

</details>

# Glossary

<details>
<summary>Glossary</summary>

Shared vocabulary for humans and agents.

## 巡回

**詳細の取得**:
1商品の詳細ページを読んで保存すること。
_Avoid_: 詳細クロール

**販売ページ**:
1つのサイトの1つの商品のページ。
_Avoid_: オファー

**文章**:
説明の欄の文字全体。
_Avoid_: description

**the_detail_outcome_reports_the_steps_that_ran**:
結果が、実行した外への操作と一致するという条件。

**the_detail_steps_of_the_outcome**:
5通りの結果のそれぞれが表す操作の並び。

**the_answer_says_whether_the_text_can_be_saved**:
答えが保存の条件と一致すること。

**the_text_can_be_saved**:
保存できる商品 ID と文章の条件。

**longest_text**:
保存する文章の上限。20000文字。

**is_blank**:
Unicode の White_Space であること。

**has_something_to_read**:
空白でない文字があること。

**holds_no_nul**:
NUL を含まないこと。

**the_page_is_ready_to_save**:
頼んだ商品のページで、文章が保存できること。

**the_detail_fetch_was_recorded**:
取得の結果が操作の記録に足されたこと。

**the_detail_save_was_recorded**:
保存の結果が操作の記録に足されたこと。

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

**fetch_detail** *(assumed)*:
robots.txt、間隔、上限を守って1ページを取得し、読めたときだけ返します。 → [`fetch_detail`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L160)

**shown_id** *(assumed)*:
ページの商品 ID を写します。 → [`shown_id`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L194)

**page_text** *(assumed)*:
ページの文章を写します。 → [`page_text`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L204)

**save_detail** *(assumed)*:
文章を1件に書き、コミットを確かめてから成功を返します。 → [`save_detail`](https://github.com/blue-jam/rainbowshoes-v2/blob/2413ce2930d487bff89e71576b1c12481a1643ac/crates/app/src/detail.rs#L220)

</details>
