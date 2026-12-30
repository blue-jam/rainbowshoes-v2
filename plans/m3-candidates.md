Status: ready to prove

# M3-1: 候補生成

| Author(s) | Tags |
| --------- | ---- |
| blue_jam  | `candidates`, `matching`, `verus` |

# Summary

- **What it does:** 商品名と詳細の文章から、関係がありそうな登録済みのキャラクターと団体を広く拾って保存します。
- **Entrypoints:**
  - `候補生成` → `generate_candidates`: 1商品の候補を作って保存し、結果を返します.

[索引](__plan__.md) · [全体の計画](m3-judgement.md) · [Research](../research/m3-candidates.md) · [Proof strategy](../research/m3-candidates.md#proof-strategy)

```mermaid
flowchart LR
  j["worker"] --> g["候補生成"]
  g --> l["商品とマスタを読む"] --> m["名前を探す"] --> s["除外して選ぶ"] --> v["保存"]
  v --> t[("product_characters<br>product_groups")]
```

**Caption:** worker が1商品ずつ、読む、探す、選ぶ、保存の順に進めます。

**取りこぼしを減らすことを優先します。** 当たりかどうかは、後の文章モデルと人が決めます。候補は、この段階では画面にも通知にも使いません。worker は10分ごとに、変わった商品の候補を作り直します。手元では `worker generate-candidates` で1回実行します。

**今の状態:** 実装し、`generate_candidates`、`select_candidates`、`plan_candidate_changes` の本体を証明しました。名前探し、単語の区切り、SQL は証明の対象外で、テストで確かめます。敵対的な確認は5回目で破れなくなりました([記録](../research/m3-candidates.md#証明と攻撃の記録))。確認したのは、作者と同じモデル(Claude Opus 5.6)の別のエージェント1つです。本番には出していません。

**作品の扱い**

作品は、今の仕組み(WORK-1: サイトの作品分類と、名前か別名が一致する作品がちょうど1つ)で付いた `products.work_id` を使います。この段階では作品を決め直しません。

| 商品の状態 | 例 | 探す範囲 | 探す語 | 自動採用(後の段階) |
| --- | --- | --- | --- | --- |
| 作品が付いている | 分類が1作品に一致 | その作品と関連作品(下の「範囲」) | フルネーム、姓、名、別名、団体名 | する |
| 分類がマスタにない | 今の Varium | 全キャラクター | 3文字以上のフルネームだけ | しない |
| 分類が2作品以上に一致 | 同じ題の作品 | 同上 | 同上 | しない |
| 分類がない | 新着の一部、複数の作品 | 同上 | 同上 | しない |

**範囲:** 作品が付いた商品では、主な作品か `character_works` が範囲の作品であるキャラクターと、範囲の作品の団体(とそのメンバー)を探します。

下の3つは、どれも `work_id` が空で、扱いは同じです。後で作品がマスタに入ると、次に一覧を読んだときに作品が付き、候補を作り直します。

**一致の決まり**

1. **対象の文章:** 商品名と、詳細の文章(まだなければ商品名だけ)。行をまたいだ一致はしない。
2. **正規化:** 文章と名前の両方を NFKC にし、空白を除き、英字を小文字にする。`後藤 ひとり` は `後藤ひとり` に一致する。
3. **短い語の区切り:** 3文字以下の語は、前後が単語の区切り(Sudachi の短い単位の境目、空白、行の端)のときだけ一致とする。英数字の語(英字か数字を含み、かなと漢字を含まない語)は、長さによらず、前後が英字や数字でないこと。かなや漢字が隣でもよい(`初音miku` の `miku` は拾う)。どちらも空白を除く前の行で判断する(`miku snow` の `miku` は拾う)。英数字の `0`〜`9` が続く間は、区切りとしない(`12号` の `2号` は一致でない)。
4. **長い名前を優先:** より長い名前の一致に完全に含まれる一致は捨てる。`綿宮あひる` の中の、別人の名 `あひる` は拾わない。同じ位置で同じ長さなら、全員を候補にする。団体名とキャラクター名の間にも当てはめる。区切りの決まりで一致でないものは、短い一致を消さない。作品名の決まりで除く一致の中にある短い一致は、同じ決まりで除かれる。
5. **作品名の中:** 探す範囲の作品の名前や別名の**一部**に当たる一致は捨てる。`涼宮ハルヒの憂鬱` の中の `涼宮ハルヒ` は拾わない。作品名と同じ長さ(`ドラえもん`)は拾う。作品が分からない商品では、この除外をしない。
6. **団体名:** 団体を候補にし、そのメンバーもキャラクターの候補にする。
7. **まとめ方:** 商品とキャラクターの組は1件。根拠は強いもの(フルネーム、別名、名、姓、団体の順。同じなら商品名が先。それも同じならどれでもよい)を1つ残す。

**保存するもの**

`product_characters`(と、同じ形の `product_groups`):

| 列 | 内容 |
| --- | --- |
| 商品、キャラクター(団体) | この組は一意 |
| 一致した語、種類、場所 | 種類はフルネーム、別名、名、姓、団体。場所は商品名か本文 |
| 人の判定、判定した時刻 | 空、承認、却下。**候補生成は書かない** |

自動の判定、スコア、モデルの版の列は、3-6 で足します。

作り直すのは、次のどれかが変わった商品です: 商品名、本文、作品、マスタ(最後に成功した取り込み)、規則の版。商品ごとに、候補を作ったときの値を記録します。

**保証しないこと**

| 内容 | 扱い |
| --- | --- |
| 文章に名前がない商品(絵だけ、「全5種」だけ) | 拾えない。画像の判定は保留 |
| マスタにない名前、表記が登録と違う名前 | 3-2、3-5、人の追加で扱う |
| 同姓、同名、一般の単語との一致 | 候補に残る。文章モデルが落とす |
| 短い語の区切りで、名前の途中を区切りと誤る、または逆 | 評価データで測る |
| 名前の一括検索、正規化、単語の区切り、SQL | 信用する部分。テストで確かめる |
| 範囲のキャラクター、団体、メンバーを漏れなく読むこと | 信用する部分(読み込みの約束)。テストで確かめる |
| どの商品の候補を作るか(変わった商品を漏れなく選ぶこと) | CAND-1〜6 は、渡された1商品の約束。選ぶ SQL と繰り返しはテストで確かめる |
| 読んだ後に人が同じ組を追加、または判定した場合 | 保存はその行を書かず、消さない。SQL なので、追加、更新、削除をテストで確かめる |
| 同じ商品の候補を2つの実行が同時に作る場合 | 読んだ後にほかの実行が保存していたら、後の保存は何も書かずに失敗を返す。記録した値が今の値と違う商品は、次の回で作り直す。SQL なので、テストで確かめる |
| 販売サイトが複数になった場合 | 今は1サイトで、1商品に販売ページは1つと仮定する。2サイト目の前に、どの本文を使うか決める |
| 取り込み以外でマスタに名前を足す場合(3-4、3-5) | 今の「最後に成功した取り込み」では気づかない。その段階で、書く側が必ず上げる版の番号に変える |
| 件数の多さ(作品の全員が候補になる本文など) | 本番の件数を見てから上限を考える |

## Decisions

- **意図の確認。** 主な作品でないキャラクターも候補にする。かなや漢字の隣の英字の名前も拾う。長い名前の中の短い名前は、団体とキャラクターの間でも捨てる。作り直す商品の選択は、証明せずテストで確かめる。**Answer:** この内容でよい。[2026-12-30](pdd-chat:pk0890af60?at=2026-12-30T14%3A31%3A10.311Z&claude=ce04ef39-9542-4e89-b5d3-eaadb3786ffb)
- **作品が分からない商品でフルネームだけが一致しても、自動採用しない。** **Answer:** [2026-12-30](pdd-chat:pk137456d6?at=2026-12-30T13%3A03%3A21.445Z&claude=ce04ef39-9542-4e89-b5d3-eaadb3786ffb)
- **仮定:** 作品が付いていれば、関連する作品(`work_relations`、1段)のキャラクターも候補にする。理由: スピンオフの商品で、原作の一覧にしかいないキャラクターを落とさないため。
- **仮定:** 作品が分からないときのフルネームは3文字以上。理由: 約4万作品の名前を全部探すので、1〜2文字は本文のあちこちに一致する。
- **仮定:** 読み(ふりがな)は探さない。理由: 商品の文章は表記で書かれる。必要なら評価データを見て足す。
- **仮定:** 人が判定していない古い候補は消す。判定した候補は残す。理由: 「何も削除しない」は取り込みの決まりで、候補は作り直せる。

# Entrypoints

## 1. `候補生成` → [`generate_candidates`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L277)

- **Description:** 1商品の候補を作って保存し、結果を返します.

### Formal Spec

<details>
<summary>Formal spec</summary>

[`app/src/candidates.rs:277-291`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L277-L291)

```rust
pub async fn generate_candidates(generator: &mut Generator, product_id: &str) -> (outcome:
    GenerateOutcome)
    ensures
        // 候補の根拠は、範囲の決まりに合う一致だけ
        // 範囲の決まりに合う一致が指すものは、すべて候補になる
        // 根拠は、そのキャラクターか団体を指す一致のうち、最も強いもの
        // 人が判定した行は、変えも消しもしない
        // 同じキャラクターか団体の候補は1件
        // 戻り値は実行した操作と一致し、「成功」はコミットできたときだけ返す
        the_generate_outcome_reports_the_steps_that_ran(
            outcome,
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
        ),
```

</details>

### Invariants

<details>
<summary>候補の根拠は、範囲の決まりに合う一致だけ</summary>

```mermaid
flowchart LR
  h["本文の一致"] --> q{"区切り、長い名前、作品名の決まりに合う?"}
  q -->|いいえ| x["候補にしない"]
  q -->|はい| c["その一致を根拠にした候補"]
```

**Caption:** どの候補にも、決まりに合う一致が1つあります。合わない一致は根拠になりません。

**Formal spec**

[`app/src/candidates.rs:277-291`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L277-L291)

```rust
pub async fn generate_candidates(generator: &mut Generator, product_id: &str) -> (outcome:
    GenerateOutcome)
    ensures
        // 候補の根拠は、範囲の決まりに合う一致だけ
        the_generate_outcome_reports_the_steps_that_ran(
            outcome,
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
        ),
```

[`domain/src/candidate.rs:542-559`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L542-L559)

```rust
pub fn select_candidates(
    hits: &Vec<Hit>,
    work_names: &Vec<Span>,
    members: &Vec<Member>,
    has_work: bool,
) -> (found: Vec<Candidate>)
    requires
        // Each span starts no later than it ends.
        every_span_is_in_order(hits@, work_names@),
    ensures
        // 候補の根拠は、範囲の決まりに合う一致だけ
        every_candidate_has_a_usable_hit(hits@, work_names@, members@, has_work, found@),
        every_usable_hit_has_its_candidates(hits@, work_names@, members@, has_work, found@),
        the_evidence_is_the_strongest(hits@, work_names@, members@, has_work, found@),
        no_pair_is_listed_twice(found@),
```

[`domain/src/candidate.rs:196-211`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L196-L211)

```rust
/// CAND-1: 候補の根拠は、範囲の決まりに合う一致だけ。
pub open spec fn every_candidate_has_a_usable_hit(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
) -> bool {
    forall|c: int|
        0 <= c < found.len() ==> {
            let h = (#[trigger] found[c]).hit as int;
            &&& 0 <= h < hits.len()
            &&& is_usable(hits[h], hits, work_names, has_work)
            &&& supports(hits[h], found[c].group, found[c].subject@, members)
        }
}
```

[`domain/src/candidate.rs:129-144`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L129-L144)

```rust
/// The occurrence counts. A product with a work drops a part of the work's own name; one without
/// counts full names of three characters or more only.
pub open spec fn is_usable(
    hit: Hit,
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    has_work: bool,
) -> bool {
    &&& stands_as_a_word(hit)
    &&& !inside_a_longer_name(hit, hits)
    &&& if has_work {
        !part_of_a_work_name(hit, work_names)
    } else {
        hit.kind == TermKind::FullName && length_of(hit.span) >= shortest_name_without_a_work()
    }
}
```

[`domain/src/candidate.rs:111-114`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L111-L114)

```rust
/// 短い語と英数字の語は、前後が単語の区切りのときだけ一致とする。
pub open spec fn stands_as_a_word(hit: Hit) -> bool {
    hit.on_boundary || (!hit.latin && length_of(hit.span) > longest_term_needing_boundary())
}
```

[`domain/src/candidate.rs:88-91`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L88-L91)

```rust
/// A term this long or shorter counts only as a word of its own.
pub open spec fn longest_term_needing_boundary() -> int {
    3
}
```

[`domain/src/candidate.rs:93-96`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L93-L96)

```rust
/// Without a work, a shorter full name is not looked for.
pub open spec fn shortest_name_without_a_work() -> int {
    3
}
```

[`domain/src/candidate.rs:98-100`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L98-L100)

```rust
pub open spec fn length_of(span: Span) -> int {
    span.end - span.start
}
```

[`domain/src/candidate.rs:153-168`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L153-L168)

```rust
/// The occurrence is a reason to judge this character (or group): its own name, or for a
/// character the name of a group it is in.
pub open spec fn supports(
    hit: Hit,
    group: bool,
    subject: Seq<char>,
    members: Seq<Member>,
) -> bool {
    if group {
        hit.kind == TermKind::Group && hit.subject@ == subject
    } else if hit.kind == TermKind::Group {
        is_member(members, hit.subject@, subject)
    } else {
        hit.subject@ == subject
    }
}
```

[`domain/src/candidate.rs:146-151`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L146-L151)

```rust
/// The character `character` is in the group `group`.
pub open spec fn is_member(members: Seq<Member>, group: Seq<char>, character: Seq<char>) -> bool {
    exists|m: int|
        0 <= m < members.len() && (#[trigger] members[m]).group@ == group && members[m].character@
            == character
}
```

**Tests**

<details>
<summary>Scenario: 作品がない商品は、3文字以上のフルネームだけを数える</summary>

```gherkin
@test @proved @spot_without_a_work_only_long_full_names
Scenario: 作品がない商品は、3文字以上のフルネームだけを数える
  Given 作品がなく、別名、名、姓、団体、2文字と3文字のフルネームの一致
  When  候補を選ぶ
  Then  3文字のフルネームの1件だけが候補になる
```

</details>

<details>
<summary>Scenario: 作品がない商品で、名や2文字の名前は数えない</summary>

```gherkin
@test @refuted @refute_without_a_work_a_given_name_counts
Scenario: 作品がない商品で、名や2文字の名前は数えない
  Given 同じ6件の一致
  When  候補が2件以上あると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 3文字以下の語は、単語の区切りが要る</summary>

```gherkin
@test @proved @spot_a_short_term_needs_word_boundaries
Scenario: 3文字以下の語は、単語の区切りが要る
  Given 区切りにない3文字の語、区切りにある3文字の語、区切りにない4文字の語
  When  候補を選ぶ
  Then  後の2つの2件が候補になる
```

</details>

<details>
<summary>Scenario: 単語の途中の短い語は数えない</summary>

```gherkin
@test @refuted @refute_a_short_term_inside_a_word_counts
Scenario: 単語の途中の短い語は数えない
  Given 同じ3件の一致
  When  候補が3件あると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 英数字の語は、長くても区切りが要る</summary>

```gherkin
@test @proved @spot_a_latin_term_always_needs_boundaries
Scenario: 英数字の語は、長くても区切りが要る
  Given 区切りにない8文字の英字の語と、区切りにある8文字の英字の語
  When  候補を選ぶ
  Then  区切りにある方の1件だけが候補になる
```

</details>

<details>
<summary>Scenario: 単語の途中の長い英字の語は数えない</summary>

```gherkin
@test @refuted @refute_a_long_latin_term_inside_a_word_counts
Scenario: 単語の途中の長い英字の語は数えない
  Given 同じ2件の一致
  When  候補が2件あると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 長い名前の中の短い名前は捨てる</summary>

```gherkin
@test @proved @spot_a_match_inside_a_longer_one_is_dropped
Scenario: 長い名前の中の短い名前は捨てる
  Given 5文字のフルネームと、その中の別人の名
  When  候補を選ぶ
  Then  フルネームの人だけが候補になる
```

</details>

<details>
<summary>Scenario: 中の名前の人は候補にしない</summary>

```gherkin
@test @refuted @refute_a_match_inside_a_longer_one_counts
Scenario: 中の名前の人は候補にしない
  Given 同じ2件の一致
  When  候補が2件あると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 作品名の一部に当たる一致は捨てる</summary>

```gherkin
@test @proved @spot_a_part_of_the_work_name_is_dropped
Scenario: 作品名の一部に当たる一致は捨てる
  Given 作品が付いた商品で、作品名の中の一致、作品名と同じ長さの一致、外の一致
  When  候補を選ぶ
  Then  作品名の中の一致を除く2件が候補になる
```

</details>

<details>
<summary>Scenario: 作品名の中の名前は候補にしない</summary>

```gherkin
@test @refuted @refute_a_part_of_the_work_name_counts
Scenario: 作品名の中の名前は候補にしない
  Given 同じ3件の一致
  When  候補が3件あると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 始まりが終わりより後でない位置は正しい</summary>

```gherkin
@test @proved @spot_spans_in_order_hold
Scenario: 始まりが終わりより後でない位置は正しい
  Given 普通の位置、長さ0の位置、空の一覧
  When  規則に当てはめる
  Then  どれも正しい並びと認める
```

</details>

<details>
<summary>Scenario: 終わりが始まりより前の位置は正しくない</summary>

```gherkin
@test @proved @spot_a_reversed_span_is_out_of_order
Scenario: 終わりが始まりより前の位置は正しくない
  Given 一致か作品名の、最初か最後の1つだけが逆の一覧
  When  規則に当てはめる
  Then  どれも正しい並びと認めない
```

</details>

<details>
<summary>Scenario: 逆の作品名を認めない</summary>

```gherkin
@test @refuted @refute_a_reversed_work_name_is_in_order
Scenario: 逆の作品名を認めない
  Given 最後の作品名の位置が逆の一覧
  When  「正しい並び」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 長さ0の位置を拒まない</summary>

```gherkin
@test @refuted @refute_a_zero_length_span_is_out_of_order
Scenario: 長さ0の位置を拒まない
  Given 長さ0の位置を含む一覧
  When  「正しくない並び」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: より長い名前に含まれる一致を見つける</summary>

```gherkin
@test @proved @spot_inside_a_longer_name_holds
Scenario: より長い名前に含まれる一致を見つける
  Given 一覧の最初か最後にある長い名前と、始まりか終わりが同じ長い名前
  When  規則に当てはめる
  Then  どれも含まれると判定する
```

</details>

<details>
<summary>Scenario: 含まれない一致を、含まれるとしない</summary>

```gherkin
@test @proved @spot_not_inside_a_longer_name
Scenario: 含まれない一致を、含まれるとしない
  Given 自分自身、同じ長さ、別の文章、別の行、一部だけの重なり、短い名前、空の一覧
  When  規則に当てはめる
  Then  どれも含まれないと判定する
```

</details>

<details>
<summary>Scenario: 区切りの決まりに合う長い名前だけが、短い一致を含む</summary>

```gherkin
@test @proved @spot_only_a_longer_word_contains
Scenario: 区切りの決まりに合う長い名前だけが、短い一致を含む
  Given 区切りにない英字か3文字の名前と、区切りにある名前か4文字の名前
  When  規則に当てはめる
  Then  後の2つだけが含むと判定する
```

</details>

<details>
<summary>Scenario: 一部だけの重なりは含むとしない</summary>

```gherkin
@test @refuted @refute_a_partial_overlap_contains
Scenario: 一部だけの重なりは含むとしない
  Given 一致の途中で終わる名前
  When  「含む」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 最後の長い名前を見落とさない</summary>

```gherkin
@test @refuted @refute_the_last_longer_name_contains_nothing
Scenario: 最後の長い名前を見落とさない
  Given 一覧の最後に長い名前
  When  「含まれない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 数える一致がある候補は正しい</summary>

```gherkin
@test @proved @spot_candidates_with_usable_hits_hold
Scenario: 数える一致がある候補は正しい
  Given 自分の名前の一致があるキャラクターと団体、団体名の一致があるメンバー、候補0件
  When  規則に当てはめる
  Then  どれも正しいと認める
```

</details>

<details>
<summary>Scenario: 数える一致がない候補は正しくない</summary>

```gherkin
@test @proved @spot_a_candidate_without_a_usable_hit_fails
Scenario: 数える一致がない候補は正しくない
  Given 一覧の終わりの次を指す候補、数えない一致、別の人の一致、団体とキャラクターの取り違え、別の団体のメンバー
  When  規則に当てはめる
  Then  どれも正しいと認めない
```

</details>

<details>
<summary>Scenario: 作品の有無で、数える一致が変わる</summary>

```gherkin
@test @proved @spot_the_work_decides_which_hits_count
Scenario: 作品の有無で、数える一致が変わる
  Given 作品名の一部、別名、2文字のフルネーム、長い名前の中の名前
  When  規則に当てはめる
  Then  作品名の一部は作品がないときだけ、別名と2文字の名前は作品があるときだけ数える
  And   長い名前の中の名前はいつも数えない
```

</details>

<details>
<summary>Scenario: 一覧の終わりの次は根拠にならない</summary>

```gherkin
@test @refuted @refute_a_hit_past_the_end_is_usable
Scenario: 一覧の終わりの次は根拠にならない
  Given 最後の一致の次の番号を指す候補
  When  「正しい候補」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: キャラクターの名前は団体の根拠にならない</summary>

```gherkin
@test @refuted @refute_a_group_takes_a_characters_hit
Scenario: キャラクターの名前は団体の根拠にならない
  Given 同じ ID のキャラクターの一致を指す団体の候補
  When  「正しい候補」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 数えない一致の候補を保存したら、成功ではない</summary>

```gherkin
@test @proved @spot_a_candidate_without_a_usable_hit_is_not_saved
Scenario: 数えない一致の候補を保存したら、成功ではない
  Given 区切りにない2文字の一致を根拠にした候補をコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 数えない一致の候補は保存できない</summary>

```gherkin
@test @refuted @refute_unusable_hit_makes_a_candidate
Scenario: 数えない一致の候補は保存できない
  Given 区切りにない2文字の一致を根拠にした候補
  When  「保存した内容は決まりに合う」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 作品がある商品は、範囲の外の名前を探さない</summary>

```gherkin
@integration @passed
Scenario: 作品がある商品は、範囲の外の名前を探さない
  Given 作品 A の商品の本文に、関係のない作品 B のキャラクター名がある
  When  候補を生成する
  Then  作品 B のキャラクターは候補にならない
```

</details>

</details>

<details>
<summary>範囲の決まりに合う一致が指すものは、すべて候補になる</summary>

```mermaid
flowchart LR
  h["決まりに合う一致"] --> k{"名前の種類"}
  k -->|キャラクター| c["その人が候補"]
  k -->|団体| g["団体とメンバー全員が候補"]
```

**Caption:** 決まりに合う一致が指すキャラクターと団体は、漏れなく候補になります。

**Formal spec**

[`app/src/candidates.rs:277-291`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L277-L291)

```rust
pub async fn generate_candidates(generator: &mut Generator, product_id: &str) -> (outcome:
    GenerateOutcome)
    ensures
        // 範囲の決まりに合う一致が指すものは、すべて候補になる
        the_generate_outcome_reports_the_steps_that_ran(
            outcome,
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
        ),
```

[`domain/src/candidate.rs:542-559`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L542-L559)

```rust
pub fn select_candidates(
    hits: &Vec<Hit>,
    work_names: &Vec<Span>,
    members: &Vec<Member>,
    has_work: bool,
) -> (found: Vec<Candidate>)
    requires
        // Each span starts no later than it ends.
        every_span_is_in_order(hits@, work_names@),
    ensures
        every_candidate_has_a_usable_hit(hits@, work_names@, members@, has_work, found@),
        // 範囲の決まりに合う一致が指すものは、すべて候補になる
        every_usable_hit_has_its_candidates(hits@, work_names@, members@, has_work, found@),
        the_evidence_is_the_strongest(hits@, work_names@, members@, has_work, found@),
        no_pair_is_listed_twice(found@),
```

[`domain/src/candidate.rs:220-235`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L220-L235)

```rust
/// CAND-2: 範囲の決まりに合う一致が指すものは、すべて候補になる。
pub open spec fn every_usable_hit_has_its_candidates(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
) -> bool {
    forall|h: int, group: bool, subject: Seq<char>|
        0 <= h < hits.len() && is_usable(hits[h], hits, work_names, has_work) && #[trigger] supports(
            hits[h],
            group,
            subject,
            members,
        ) ==> is_listed(found, group, subject)
}
```

[`domain/src/candidate.rs:213-218`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L213-L218)

```rust
/// The pair is among the candidates.
pub open spec fn is_listed(found: Seq<Candidate>, group: bool, subject: Seq<char>) -> bool {
    exists|c: int|
        0 <= c < found.len() && (#[trigger] found[c]).group == group && found[c].subject@
            == subject
}
```

[`domain/src/candidate.rs:116-122`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L116-L122)

```rust
pub open spec fn inside_a_longer_name(hit: Hit, hits: Seq<Hit>) -> bool {
    exists|i: int|
        0 <= i < hits.len() && stands_as_a_word(#[trigger] hits[i]) && strictly_inside(
            hit.span,
            hits[i].span,
        )
}
```

[`domain/src/candidate.rs:102-109`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L102-L109)

```rust
/// `inner` lies within `outer` on the same line, and is shorter.
pub open spec fn strictly_inside(inner: Span, outer: Span) -> bool {
    &&& inner.field == outer.field
    &&& inner.line == outer.line
    &&& outer.start <= inner.start
    &&& inner.end <= outer.end
    &&& length_of(inner) < length_of(outer)
}
```

[`domain/src/candidate.rs:124-127`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L124-L127)

```rust
pub open spec fn part_of_a_work_name(hit: Hit, work_names: Seq<Span>) -> bool {
    exists|i: int|
        0 <= i < work_names.len() && strictly_inside(hit.span, #[trigger] work_names[i])
}
```

**Tests**

<details>
<summary>Scenario: 商品名のフルネームは候補になる</summary>

```gherkin
@test @proved @spot_a_full_name_is_a_candidate
Scenario: 商品名のフルネームは候補になる
  Given 作品が付いた商品の、商品名のフルネームの一致
  When  候補を選ぶ
  Then  その人が、その一致を根拠に候補になる
```

</details>

<details>
<summary>Scenario: フルネームを落とさない</summary>

```gherkin
@test @refuted @refute_a_full_name_is_dropped
Scenario: フルネームを落とさない
  Given 同じ一致
  When  候補が0件と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ場所の同じ長さの名前は、全員を残す</summary>

```gherkin
@test @proved @spot_the_same_span_keeps_everyone
Scenario: 同じ場所の同じ長さの名前は、全員を残す
  Given 同じ4文字に一致する2人
  When  候補を選ぶ
  Then  2人とも候補になる
```

</details>

<details>
<summary>Scenario: 同じ名前の一方を捨てない</summary>

```gherkin
@test @refuted @refute_the_same_span_keeps_one
Scenario: 同じ名前の一方を捨てない
  Given 同じ2件の一致
  When  候補が1件だけあると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ行で完全に含まれる一致だけを捨てる</summary>

```gherkin
@test @proved @spot_only_containment_in_the_same_line_drops
Scenario: 同じ行で完全に含まれる一致だけを捨てる
  Given 一部が重なる2件と、別の行、別の文章の一致
  When  候補を選ぶ
  Then  4件とも候補になる
```

</details>

<details>
<summary>Scenario: 別の行の一致は、長い名前で消えない</summary>

```gherkin
@test @refuted @refute_another_line_is_shadowed
Scenario: 別の行の一致は、長い名前で消えない
  Given 同じ4件の一致
  When  候補が2件だけあると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 作品がない商品は、作品名で捨てない</summary>

```gherkin
@test @proved @spot_without_a_work_work_names_drop_nothing
Scenario: 作品がない商品は、作品名で捨てない
  Given 作品がなく、作品名の範囲の中にあるフルネーム
  When  候補を選ぶ
  Then  その人が候補になる
```

</details>

<details>
<summary>Scenario: 作品がなければ作品名の除外をしない</summary>

```gherkin
@test @refuted @refute_without_a_work_work_names_drop
Scenario: 作品がなければ作品名の除外をしない
  Given 同じ一致
  When  候補が0件と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 団体名は、団体とメンバーを候補にする</summary>

```gherkin
@test @proved @spot_a_group_brings_its_members
Scenario: 団体名は、団体とメンバーを候補にする
  Given 団体 g の名前の一致と、g の2人、別の団体の1人
  When  候補を選ぶ
  Then  g と2人の3件が、同じ一致を根拠に候補になる
```

</details>

<details>
<summary>Scenario: 団体だけを返さない</summary>

```gherkin
@test @refuted @refute_a_group_brings_no_members
Scenario: 団体だけを返さない
  Given 同じ一致とメンバー
  When  候補が1件だけあると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 区切りで外れた長い一致は、短い一致を消さない</summary>

```gherkin
@test @proved @spot_a_match_rejected_at_a_boundary_shadows_nothing
Scenario: 区切りで外れた長い一致は、短い一致を消さない
  Given 区切りにない8文字の英字の語と、その中の区切りにある4文字の語
  When  候補を選ぶ
  Then  4文字の語の人が候補になる
```

</details>

<details>
<summary>Scenario: 外れた一致は他を消さない</summary>

```gherkin
@test @refuted @refute_a_rejected_match_shadows
Scenario: 外れた一致は他を消さない
  Given 同じ2件の一致
  When  候補が0件と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 一覧にある組を見つける</summary>

```gherkin
@test @proved @spot_a_listed_pair_is_found
Scenario: 一覧にある組を見つける
  Given 最初、途中、最後にある組
  When  規則に当てはめる
  Then  どれも一覧にあると判定する
```

</details>

<details>
<summary>Scenario: 一覧にない組を、あるとしない</summary>

```gherkin
@test @proved @spot_an_unlisted_pair_is_not_found
Scenario: 一覧にない組を、あるとしない
  Given 種別だけが違う組、ID だけが違う組、空の一覧
  When  規則に当てはめる
  Then  どれも一覧にないと判定する
```

</details>

<details>
<summary>Scenario: 団体をキャラクターとして数えない</summary>

```gherkin
@test @refuted @refute_a_group_is_listed_as_a_character
Scenario: 団体をキャラクターとして数えない
  Given 団体だけの一覧
  When  「同じ ID のキャラクターがある」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 最後の候補を見落とさない</summary>

```gherkin
@test @refuted @refute_the_last_candidate_is_not_listed
Scenario: 最後の候補を見落とさない
  Given 最後に目当ての組がある一覧
  When  「その組がない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 数える一致の指すものがそろえば正しい</summary>

```gherkin
@test @proved @spot_every_usable_hit_is_answered
Scenario: 数える一致の指すものがそろえば正しい
  Given キャラクター、団体、メンバーがそろった候補の順番違い、数えない一致だけの場合、余分な候補がある場合
  When  規則に当てはめる
  Then  どれも漏れがないと認める
```

</details>

<details>
<summary>Scenario: 数える一致の指すものが欠ければ漏れ</summary>

```gherkin
@test @proved @spot_an_unanswered_usable_hit_fails
Scenario: 数える一致の指すものが欠ければ漏れ
  Given 最初か最後の一致の人、団体、メンバーのどれかが欠けた候補と、種別を取り違えた候補
  When  規則に当てはめる
  Then  どれも漏れがないと認めない
```

</details>

<details>
<summary>Scenario: メンバーを落とさない</summary>

```gherkin
@test @refuted @refute_a_member_may_be_left_out
Scenario: メンバーを落とさない
  Given 団体の一致と、メンバーが欠けた候補
  When  「漏れがない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 数えない一致に候補は要らない</summary>

```gherkin
@test @refuted @refute_an_unusable_hit_needs_a_candidate
Scenario: 数えない一致に候補は要らない
  Given 数えない一致だけと、候補0件
  When  「漏れがある」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 候補が欠けた保存は、成功ではない</summary>

```gherkin
@test @proved @spot_a_usable_hit_without_a_candidate_is_not_saved
Scenario: 候補が欠けた保存は、成功ではない
  Given 2人の一致のうち1人だけを候補にしてコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 見つけた人を保存から落とさない</summary>

```gherkin
@test @refuted @refute_found_name_may_be_left_out
Scenario: 見つけた人を保存から落とさない
  Given 2人の一致のうち1人だけの候補
  When  「保存した内容は決まりに合う」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: かなの隣の英字の名前を拾う</summary>

```gherkin
@integration @passed
Scenario: かなの隣の英字の名前を拾う
  Given 別名 miku と、本文の「初音miku」
  When  候補を生成する
  Then  その人が候補になる
```

</details>

<details>
<summary>Scenario: 空白と全角の違いがあっても拾う</summary>

```gherkin
@integration @passed
Scenario: 空白と全角の違いがあっても拾う
  Given 登録名「後藤ひとり」と、本文の「後藤　ひとり」
  When  候補を生成する
  Then  後藤ひとりが候補になる
```

</details>

<details>
<summary>Scenario: 関連する作品と団体のメンバーを読む</summary>

```gherkin
@integration @passed
Scenario: 関連する作品と団体のメンバーを読む
  Given 作品の関連作品にだけいるキャラクターと、範囲の団体のメンバー
  When  候補を生成する
  Then  名前が本文にあるキャラクターと、団体のメンバーが候補になる
```

</details>

</details>

<details>
<summary>根拠は、そのキャラクターか団体を指す一致のうち、最も強いもの</summary>

```mermaid
flowchart LR
  a["同じ人を指す一致"] --> k["フルネーム、別名、名、姓、団体の順"] --> f["同じ種類なら商品名が先"] --> e["根拠は1つ"]
```

**Caption:** 根拠には、種類が最も強い一致を残します。場所は種類が同じときだけ比べます。

**Formal spec**

[`app/src/candidates.rs:277-291`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L277-L291)

```rust
pub async fn generate_candidates(generator: &mut Generator, product_id: &str) -> (outcome:
    GenerateOutcome)
    ensures
        // 根拠は、そのキャラクターか団体を指す一致のうち、最も強いもの
        the_generate_outcome_reports_the_steps_that_ran(
            outcome,
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
        ),
```

[`domain/src/candidate.rs:542-559`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L542-L559)

```rust
pub fn select_candidates(
    hits: &Vec<Hit>,
    work_names: &Vec<Span>,
    members: &Vec<Member>,
    has_work: bool,
) -> (found: Vec<Candidate>)
    requires
        // Each span starts no later than it ends.
        every_span_is_in_order(hits@, work_names@),
    ensures
        every_candidate_has_a_usable_hit(hits@, work_names@, members@, has_work, found@),
        every_usable_hit_has_its_candidates(hits@, work_names@, members@, has_work, found@),
        // 根拠は、そのキャラクターか団体を指す一致のうち、最も強いもの
        the_evidence_is_the_strongest(hits@, work_names@, members@, has_work, found@),
        no_pair_is_listed_twice(found@),
```

[`domain/src/candidate.rs:237-254`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L237-L254)

```rust
/// CAND-3: 根拠は、そのキャラクターか団体を指す一致のうち、最も強いもの。
pub open spec fn the_evidence_is_the_strongest(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
) -> bool {
    forall|c: int, h: int|
        0 <= c < found.len() && 0 <= h < hits.len() && is_usable(
            #[trigger] hits[h],
            hits,
            work_names,
            has_work,
        ) && supports(hits[h], (#[trigger] found[c]).group, found[c].subject@, members) ==> strength(
            hits[found[c].hit as int],
        ) <= strength(hits[h])
}
```

[`domain/src/candidate.rs:180-186`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L180-L186)

```rust
/// Lower is stronger: the kind of name first, then the product's name before its detail.
pub open spec fn strength(hit: Hit) -> int {
    2 * kind_rank(hit.kind) + match hit.span.field {
        Field::ProductName => 0int,
        Field::Detail => 1int,
    }
}
```

[`domain/src/candidate.rs:170-178`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L170-L178)

```rust
pub open spec fn kind_rank(kind: TermKind) -> int {
    match kind {
        TermKind::FullName => 0,
        TermKind::Alias => 1,
        TermKind::GivenName => 2,
        TermKind::FamilyName => 3,
        TermKind::Group => 4,
    }
}
```

**Tests**

<details>
<summary>Scenario: フルネームは、名や団体より強い</summary>

```gherkin
@test @proved @spot_the_strongest_hit_is_the_evidence
Scenario: フルネームは、名や団体より強い
  Given 商品名に団体と名、本文に同じ人のフルネーム
  When  候補を選ぶ
  Then  その人の根拠は本文のフルネームになる
```

</details>

<details>
<summary>Scenario: 1人に複数の候補を作らない</summary>

```gherkin
@test @refuted @refute_a_weaker_hit_is_kept_too
Scenario: 1人に複数の候補を作らない
  Given 同じ3件の一致
  When  候補が3件以上あると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ種類なら、商品名の一致が根拠</summary>

```gherkin
@test @proved @spot_the_product_name_beats_the_detail
Scenario: 同じ種類なら、商品名の一致が根拠
  Given 本文と商品名に同じ人のフルネーム
  When  候補を選ぶ
  Then  根拠は商品名の一致になる
```

</details>

<details>
<summary>Scenario: 本文の方を根拠にしない</summary>

```gherkin
@test @refuted @refute_the_detail_beats_the_product_name
Scenario: 本文の方を根拠にしない
  Given 同じ2件の一致
  When  根拠が本文の一致と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 別名、名、姓の順に強い</summary>

```gherkin
@test @proved @spot_an_alias_beats_a_given_name_beats_a_family_name
Scenario: 別名、名、姓の順に強い
  Given ある人の姓、名、別名と、別の人の姓、名
  When  候補を選ぶ
  Then  根拠は1人目が別名、2人目が名になる
```

</details>

<details>
<summary>Scenario: 場所は種類より先にしない</summary>

```gherkin
@test @refuted @refute_the_product_name_beats_the_kind
Scenario: 場所は種類より先にしない
  Given 同じ5件の一致
  When  根拠に姓か商品名の名が選ばれると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 本文のフルネームは、商品名の別名より強い</summary>

```gherkin
@test @proved @spot_a_full_name_in_the_detail_beats_an_alias_in_the_name
Scenario: 本文のフルネームは、商品名の別名より強い
  Given 商品名に別名、本文に同じ人のフルネーム
  When  候補を選ぶ
  Then  根拠は本文のフルネームになる
```

</details>

<details>
<summary>Scenario: 商品名の別名を根拠にしない</summary>

```gherkin
@test @refuted @refute_an_alias_in_the_name_beats_a_full_name
Scenario: 商品名の別名を根拠にしない
  Given 同じ2件の一致
  When  根拠が商品名の別名と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 種類の強さの順は、場所より先に効く</summary>

```gherkin
@test @proved @spot_kinds_are_ordered_by_strength
Scenario: 種類の強さの順は、場所より先に効く
  Given 隣り合う種類の組を、同じ文章と、強い方が本文で弱い方が商品名の場合
  When  規則に当てはめる
  Then  フルネーム、別名、名、姓、団体の順に強い
```

</details>

<details>
<summary>Scenario: どの種類でも、商品名が本文より強い</summary>

```gherkin
@test @proved @spot_the_product_name_is_stronger_than_the_detail
Scenario: どの種類でも、商品名が本文より強い
  Given 5つの種類それぞれの、商品名と本文の一致
  When  規則に当てはめる
  Then  どれも商品名の方が強い
```

</details>

<details>
<summary>Scenario: 強さは種類と文章だけで決まる</summary>

```gherkin
@test @proved @spot_only_kind_and_text_make_strength
Scenario: 強さは種類と文章だけで決まる
  Given 同じ種類、同じ文章で、人、位置、長さ、区切りが違う2件
  When  規則に当てはめる
  Then  強さは同じ
```

</details>

<details>
<summary>Scenario: 商品名の姓は、本文の名に並ばない</summary>

```gherkin
@test @refuted @refute_a_family_name_is_as_strong_as_a_given_name
Scenario: 商品名の姓は、本文の名に並ばない
  Given 商品名の姓と、本文の名
  When  「姓が名と同じかそれより強い」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 長さは強さに関係ない</summary>

```gherkin
@test @refuted @refute_a_longer_hit_is_stronger
Scenario: 長さは強さに関係ない
  Given 同じ種類で長さが違う2件
  When  「長い方が強い」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 最も強い一致を根拠にした候補は正しい</summary>

```gherkin
@test @proved @spot_the_strongest_evidence_holds
Scenario: 最も強い一致を根拠にした候補は正しい
  Given 組ごとに最も強い一致を指す候補と、同じ強さの2件のどちらかを指す候補
  When  規則に当てはめる
  Then  どれも正しいと認める
```

</details>

<details>
<summary>Scenario: 弱い一致を根拠にした候補は正しくない</summary>

```gherkin
@test @proved @spot_weaker_evidence_fails
Scenario: 弱い一致を根拠にした候補は正しくない
  Given 弱い種類か、同じ種類で本文の一致を指す、最初か最後の候補
  When  規則に当てはめる
  Then  どれも正しいと認めない
```

</details>

<details>
<summary>Scenario: 別の組の一致とは比べない</summary>

```gherkin
@test @proved @spot_only_hits_of_the_same_pair_compete
Scenario: 別の組の一致とは比べない
  Given 同じ ID の団体とキャラクター、別のキャラクター、数えない強い一致
  When  規則に当てはめる
  Then  どれも候補の根拠に影響しない
```

</details>

<details>
<summary>Scenario: 商品名の一致があれば、本文では足りない</summary>

```gherkin
@test @refuted @refute_the_detail_is_good_enough_evidence
Scenario: 商品名の一致があれば、本文では足りない
  Given 本文の一致を指す候補と、商品名の同じ種類の一致
  When  「最も強い根拠」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ強さの2件目を拒まない</summary>

```gherkin
@test @refuted @refute_equally_strong_evidence_is_refused
Scenario: 同じ強さの2件目を拒まない
  Given 同じ強さの2件の、2件目を指す候補
  When  「正しくない根拠」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 弱い根拠の保存は、成功ではない</summary>

```gherkin
@test @proved @spot_evidence_that_is_not_the_strongest_is_not_saved
Scenario: 弱い根拠の保存は、成功ではない
  Given フルネームの一致があるのに姓を根拠にしてコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 弱い根拠は保存できない</summary>

```gherkin
@test @refuted @refute_weaker_evidence_is_chosen
Scenario: 弱い根拠は保存できない
  Given フルネームの一致があるのに姓を根拠にした候補
  When  「保存した内容は決まりに合う」と主張する
  Then  Verus は主張を拒否する
```

</details>

</details>

<details>
<summary>人が判定した行は、変えも消しもしない</summary>

```mermaid
flowchart LR
  r["保存済みの行"] --> q{"人が判定した?"}
  q -->|はい| k["変えない、消さない"]
  q -->|いいえ| u["更新か削除"]
```

**Caption:** 人が承認または却下した行には、書き込みがありません。

**Formal spec**

[`app/src/candidates.rs:277-291`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L277-L291)

```rust
pub async fn generate_candidates(generator: &mut Generator, product_id: &str) -> (outcome:
    GenerateOutcome)
    ensures
        // 人が判定した行は、変えも消しもしない
        the_generate_outcome_reports_the_steps_that_ran(
            outcome,
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
        ),
```

[`domain/src/candidate.rs:892-907`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L892-L907)

```rust
pub fn plan_candidate_changes(stored: &Vec<StoredCandidate>, found: &Vec<Candidate>) -> (changes:
    Vec<CandidateChange>)
    requires
        // The database keeps one row for each pair.
        no_two_stored_rows_share_a_pair(stored@),
        // The new candidates hold each pair once.
        no_pair_is_listed_twice(found@),
    ensures
        // 人が判定した行は、変えも消しもしない
        judged_rows_are_left_alone(stored@, changes@),
        each_change_fits_the_rows(stored@, found@, changes@),
        // Note: a new candidate is written, a stale row is deleted, and neither twice.
        every_candidate_is_saved(stored@, found@, changes@),
        every_stale_row_is_deleted(stored@, found@, changes@),
        nothing_is_changed_twice(changes@),
```

[`domain/src/candidate.rs:684-695`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L684-L695)

```rust
/// CAND-4: 人が判定した行は、変えも消しもしない。
pub open spec fn judged_rows_are_left_alone(
    stored: Seq<StoredCandidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> match #[trigger] changes[c] {
            CandidateChange::Insert { .. } => true,
            CandidateChange::Update { row, .. } => row < stored.len() && !stored[row as int].judged,
            CandidateChange::Delete { row } => row < stored.len() && !stored[row as int].judged,
        }
}
```

**Tests**

<details>
<summary>Scenario: 判定した行は、また見つかっても書かない</summary>

```gherkin
@test @proved @spot_judged_rows_are_never_written
Scenario: 判定した行は、また見つかっても書かない
  Given 判定した2行と、その一方だけを含む新しい候補
  When  変更を決める
  Then  変更は0件
```

</details>

<details>
<summary>Scenario: 判定した行を触らない</summary>

```gherkin
@test @refuted @refute_a_judged_row_is_written
Scenario: 判定した行を触らない
  Given 同じ行と候補
  When  変更が1件以上あると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 判定した行に触らない変更は正しい</summary>

```gherkin
@test @proved @spot_changes_beside_judged_rows_hold
Scenario: 判定した行に触らない変更は正しい
  Given 未判定の行の更新と削除、番号が判定した行と同じ追加、変更0件
  When  規則に当てはめる
  Then  どれも正しいと認める
```

</details>

<details>
<summary>Scenario: 判定した行に触る変更は正しくない</summary>

```gherkin
@test @proved @spot_a_change_of_a_judged_row_fails
Scenario: 判定した行に触る変更は正しくない
  Given 最初か最後の判定した行の更新と削除、行の終わりの次を指す変更
  When  規則に当てはめる
  Then  どれも正しいと認めない
```

</details>

<details>
<summary>Scenario: 判定した行を消さない</summary>

```gherkin
@test @refuted @refute_a_judged_row_may_be_deleted
Scenario: 判定した行を消さない
  Given 最後の判定した行の削除
  When  「正しい変更」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 追加は行に触らない</summary>

```gherkin
@test @refuted @refute_an_insert_changes_a_judged_row
Scenario: 追加は行に触らない
  Given 番号が判定した行と同じ追加
  When  「判定した行に触る」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 判定した行を更新した保存は、成功ではない</summary>

```gherkin
@test @proved @spot_a_change_to_a_judged_row_is_not_saved
Scenario: 判定した行を更新した保存は、成功ではない
  Given 判定した行を更新してコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 判定した行の更新は保存できない</summary>

```gherkin
@test @refuted @refute_judged_row_is_updated
Scenario: 判定した行の更新は保存できない
  Given 判定した行の更新
  When  「保存した内容は決まりに合う」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 読んだ後に人が判定した行は、保存で変わらない</summary>

```gherkin
@integration @passed
Scenario: 読んだ後に人が判定した行は、保存で変わらない
  Given 候補の読み込みの後で、人がその組を却下する
  When  候補を保存する
  Then  行の判定も根拠も、却下した時のまま
```

</details>

<details>
<summary>Scenario: 人の判定の列は書かない</summary>

```gherkin
@integration @passed
Scenario: 人の判定の列は書かない
  Given 判定のない候補の行
  When  候補を作り直す
  Then  判定と判定した時刻は空のまま
```

</details>

</details>

<details>
<summary>同じキャラクターか団体の候補は1件</summary>

```mermaid
flowchart LR
  n["新しい候補"] --> q{"同じ組の行がある?"}
  q -->|ない| i["追加"]
  q -->|ある| u["更新"]
  s["候補にない行"] --> d["削除"]
```

**Caption:** 商品とキャラクター(団体)の組は、追加ではなく更新で1件を保ちます。判定した行は変えません。

**Formal spec**

[`app/src/candidates.rs:277-291`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L277-L291)

```rust
pub async fn generate_candidates(generator: &mut Generator, product_id: &str) -> (outcome:
    GenerateOutcome)
    ensures
        // 同じキャラクターか団体の候補は1件
        the_generate_outcome_reports_the_steps_that_ran(
            outcome,
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
        ),
```

[`domain/src/candidate.rs:542-559`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L542-L559)

```rust
pub fn select_candidates(
    hits: &Vec<Hit>,
    work_names: &Vec<Span>,
    members: &Vec<Member>,
    has_work: bool,
) -> (found: Vec<Candidate>)
    requires
        // Each span starts no later than it ends.
        every_span_is_in_order(hits@, work_names@),
    ensures
        every_candidate_has_a_usable_hit(hits@, work_names@, members@, has_work, found@),
        every_usable_hit_has_its_candidates(hits@, work_names@, members@, has_work, found@),
        the_evidence_is_the_strongest(hits@, work_names@, members@, has_work, found@),
        // 同じキャラクターか団体の候補は1件
        no_pair_is_listed_twice(found@),
```

[`domain/src/candidate.rs:892-907`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L892-L907)

```rust
pub fn plan_candidate_changes(stored: &Vec<StoredCandidate>, found: &Vec<Candidate>) -> (changes:
    Vec<CandidateChange>)
    requires
        // The database keeps one row for each pair.
        no_two_stored_rows_share_a_pair(stored@),
        // The new candidates hold each pair once.
        no_pair_is_listed_twice(found@),
    ensures
        judged_rows_are_left_alone(stored@, changes@),
        // 同じキャラクターか団体の候補は1件
        each_change_fits_the_rows(stored@, found@, changes@),
        // Note: a new candidate is written, a stale row is deleted, and neither twice.
        every_candidate_is_saved(stored@, found@, changes@),
        every_stale_row_is_deleted(stored@, found@, changes@),
        nothing_is_changed_twice(changes@),
```

[`domain/src/candidate.rs:256-261`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L256-L261)

```rust
/// CAND-5: 同じキャラクターか団体の候補は1件。
pub open spec fn no_pair_is_listed_twice(found: Seq<Candidate>) -> bool {
    forall|i: int, j: int|
        0 <= i < found.len() && 0 <= j < found.len() && (#[trigger] found[i]).group == (
        #[trigger] found[j]).group && found[i].subject@ == found[j].subject@ ==> i == j
}
```

[`domain/src/candidate.rs:714-730`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L714-L730)

```rust
/// Each change is one the rows and the candidates call for: a new pair is inserted, a saved pair
/// is updated, a pair no longer found is deleted.
pub open spec fn each_change_fits_the_rows(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|c: int|
        0 <= c < changes.len() ==> match #[trigger] changes[c] {
            CandidateChange::Insert { found: f } => f < found.len() && forall|r: int|
                0 <= r < stored.len() ==> !same_pair(#[trigger] stored[r], found[f as int]),
            CandidateChange::Update { row, found: f } => row < stored.len() && f < found.len()
                && same_pair(stored[row as int], found[f as int]),
            CandidateChange::Delete { row } => row < stored.len() && forall|f: int|
                0 <= f < found.len() ==> !same_pair(stored[row as int], #[trigger] found[f]),
        }
}
```

[`domain/src/candidate.rs:672-675`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L672-L675)

```rust
/// The saved row and the candidate are the same character or group.
pub open spec fn same_pair(row: StoredCandidate, candidate: Candidate) -> bool {
    row.group == candidate.group && row.subject@ == candidate.subject@
}
```

[`domain/src/candidate.rs:744-752`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L744-L752)

```rust
/// Every candidate is written, unless a person already judged its row.
pub open spec fn every_candidate_is_saved(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|f: int|
        0 <= f < found.len() ==> is_saved_or_judged(stored, #[trigger] found[f], changes, f)
}
```

[`domain/src/candidate.rs:732-742`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L732-L742)

```rust
/// The candidate is in a change, or a person judged the row of its pair.
pub open spec fn is_saved_or_judged(
    stored: Seq<StoredCandidate>,
    candidate: Candidate,
    changes: Seq<CandidateChange>,
    f: int,
) -> bool {
    (exists|c: int| 0 <= c < changes.len() && written(#[trigger] changes[c]) == Some(f)) || (
    exists|r: int|
        0 <= r < stored.len() && (#[trigger] stored[r]).judged && same_pair(stored[r], candidate))
}
```

[`domain/src/candidate.rs:754-764`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L754-L764)

```rust
/// Every row no person judged, and no longer found, is deleted.
pub open spec fn every_stale_row_is_deleted(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    forall|r: int|
        0 <= r < stored.len() && !(#[trigger] stored[r]).judged && (forall|f: int|
            0 <= f < found.len() ==> !same_pair(stored[r], #[trigger] found[f])) ==> exists|c: int|
            0 <= c < changes.len() && touched(#[trigger] changes[c]) == Some(r)
}
```

[`domain/src/candidate.rs:766-773`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L766-L773)

```rust
/// No row and no candidate is in two changes.
pub open spec fn nothing_is_changed_twice(changes: Seq<CandidateChange>) -> bool {
    forall|i: int, j: int|
        0 <= i < changes.len() && 0 <= j < changes.len() && ((touched(#[trigger] changes[i])
            is Some && touched(changes[i]) == touched(#[trigger] changes[j])) || (written(
            changes[i],
        ) is Some && written(changes[i]) == written(changes[j]))) ==> i == j
}
```

[`domain/src/candidate.rs:697-704`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L697-L704)

```rust
/// The candidate that a change writes, and the row it touches.
pub open spec fn written(change: CandidateChange) -> Option<int> {
    match change {
        CandidateChange::Insert { found } => Some(found as int),
        CandidateChange::Update { found, .. } => Some(found as int),
        CandidateChange::Delete { .. } => None,
    }
}
```

[`domain/src/candidate.rs:706-712`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L706-L712)

```rust
pub open spec fn touched(change: CandidateChange) -> Option<int> {
    match change {
        CandidateChange::Insert { .. } => None,
        CandidateChange::Update { row, .. } => Some(row as int),
        CandidateChange::Delete { row } => Some(row as int),
    }
}
```

**Tests**

<details>
<summary>Scenario: また見つかった未判定の行は更新する</summary>

```gherkin
@test @proved @spot_an_unjudged_row_found_again_is_updated
Scenario: また見つかった未判定の行は更新する
  Given 未判定の行と、同じ組の候補
  When  変更を決める
  Then  その行の更新が1件
```

</details>

<details>
<summary>Scenario: 保存済みの組を追加しない</summary>

```gherkin
@test @refuted @refute_a_saved_pair_is_inserted_again
Scenario: 保存済みの組を追加しない
  Given 同じ行と候補
  When  変更が追加1件と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 見つからない未判定の行は消す</summary>

```gherkin
@test @proved @spot_an_unjudged_row_not_found_is_deleted
Scenario: 見つからない未判定の行は消す
  Given キャラクター a の未判定の行と、団体 a の候補
  When  変更を決める
  Then  団体の追加と、行の削除の2件
```

</details>

<details>
<summary>Scenario: 同じ ID の団体で、キャラクターの行を更新しない</summary>

```gherkin
@test @refuted @refute_a_group_updates_a_character_row
Scenario: 同じ ID の団体で、キャラクターの行を更新しない
  Given 同じ行と候補
  When  変更が1件だけあると主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 違う候補は同じ組ではない</summary>

```gherkin
@test @proved @spot_different_candidates_share_no_pair
Scenario: 違う候補は同じ組ではない
  Given 種別だけ、または ID だけが違う候補、0件、1件
  When  規則に当てはめる
  Then  どれも重複がないと認める
```

</details>

<details>
<summary>Scenario: 同じ組の候補が2件あれば重複</summary>

```gherkin
@test @proved @spot_a_repeated_candidate_pair_fails
Scenario: 同じ組の候補が2件あれば重複
  Given 隣どうし、または最初と最後が同じ組で、根拠が違う場合も含む候補
  When  規則に当てはめる
  Then  どれも重複がないと認めない
```

</details>

<details>
<summary>Scenario: 根拠が違っても、同じ組は2件にしない</summary>

```gherkin
@test @refuted @refute_a_candidate_pair_may_repeat
Scenario: 根拠が違っても、同じ組は2件にしない
  Given 根拠だけが違う同じ組の2件
  When  「重複がない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ ID の団体とキャラクターは重複ではない</summary>

```gherkin
@test @refuted @refute_a_group_candidate_repeats_a_character
Scenario: 同じ ID の団体とキャラクターは重複ではない
  Given 同じ ID の団体とキャラクターの候補
  When  「重複がある」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 違う行は同じ組ではない</summary>

```gherkin
@test @proved @spot_different_stored_rows_share_no_pair
Scenario: 違う行は同じ組ではない
  Given 種別だけ、または ID だけが違う行、0件、1件
  When  規則に当てはめる
  Then  どれも重複がないと認める
```

</details>

<details>
<summary>Scenario: 同じ組の行が2件あれば重複</summary>

```gherkin
@test @proved @spot_a_repeated_row_pair_fails
Scenario: 同じ組の行が2件あれば重複
  Given 隣どうし、または最初と最後が同じ組で、判定が違う場合も含む行
  When  規則に当てはめる
  Then  どれも重複がないと認めない
```

</details>

<details>
<summary>Scenario: 判定が違っても、同じ組の行は2件にしない</summary>

```gherkin
@test @refuted @refute_a_row_pair_may_repeat
Scenario: 判定が違っても、同じ組の行は2件にしない
  Given 判定だけが違う同じ組の2行
  When  「重複がない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ ID の団体の行とキャラクターの行は重複ではない</summary>

```gherkin
@test @refuted @refute_a_group_row_repeats_a_character
Scenario: 同じ ID の団体の行とキャラクターの行は重複ではない
  Given 同じ ID の団体とキャラクターの行
  When  「重複がある」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 行と候補に合う変更は正しい</summary>

```gherkin
@test @proved @spot_fitting_changes_hold
Scenario: 行と候補に合う変更は正しい
  Given 新しい組の追加、保存済みの組の更新、見つからない組の削除を、まとめて、または順番を変えて
  When  規則に当てはめる
  Then  どれも合うと認める
```

</details>

<details>
<summary>Scenario: 保存済みの組の追加は合わない</summary>

```gherkin
@test @proved @spot_an_insert_of_a_saved_pair_does_not_fit
Scenario: 保存済みの組の追加は合わない
  Given 最初か最後の行と同じ組の追加と、候補の終わりの次を指す追加
  When  規則に当てはめる
  Then  どれも合うと認めない
```

</details>

<details>
<summary>Scenario: 違う組への更新は合わない</summary>

```gherkin
@test @proved @spot_an_update_across_pairs_does_not_fit
Scenario: 違う組への更新は合わない
  Given ID だけ、または種別だけが違う候補からの更新と、終わりの次の行か候補を指す更新
  When  規則に当てはめる
  Then  どれも合うと認めない
```

</details>

<details>
<summary>Scenario: 見つかった組の削除は合わない</summary>

```gherkin
@test @proved @spot_a_delete_of_a_found_pair_does_not_fit
Scenario: 見つかった組の削除は合わない
  Given 最初か最後の候補と同じ組の行の削除と、終わりの次の行の削除
  When  規則に当てはめる
  Then  どれも合うと認めない
```

</details>

<details>
<summary>Scenario: 団体の候補でキャラクターの行を更新しない</summary>

```gherkin
@test @refuted @refute_a_group_candidate_fits_a_character_row
Scenario: 団体の候補でキャラクターの行を更新しない
  Given 同じ ID の団体の候補から、キャラクターの行への更新
  When  「合う変更」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 追加、更新、削除がそろった変更を拒まない</summary>

```gherkin
@test @refuted @refute_a_mixed_plan_does_not_fit
Scenario: 追加、更新、削除がそろった変更を拒まない
  Given 正しい組の追加、更新、削除
  When  「合わない変更」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: ない行を消さない</summary>

```gherkin
@test @refuted @refute_a_row_past_the_end_may_be_deleted
Scenario: ない行を消さない
  Given 行の終わりの次を指す削除
  When  「合う変更」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: すべての候補を書く変更は正しい</summary>

```gherkin
@test @proved @spot_saved_candidates_hold
Scenario: すべての候補を書く変更は正しい
  Given 順番の違う更新と追加、最初か最後に判定した行がある候補、候補0件
  When  規則に当てはめる
  Then  どれも漏れがないと認める
```

</details>

<details>
<summary>Scenario: 書かれない候補があれば漏れ</summary>

```gherkin
@test @proved @spot_an_unsaved_candidate_fails
Scenario: 書かれない候補があれば漏れ
  Given 最初か最後の候補の書き込みがない変更と、削除や別の番号で代えた変更
  When  規則に当てはめる
  Then  どれも漏れがないと認めない
```

</details>

<details>
<summary>Scenario: 別の組の判定した行は、書かない理由にならない</summary>

```gherkin
@test @proved @spot_another_pairs_judged_row_excuses_nothing
Scenario: 別の組の判定した行は、書かない理由にならない
  Given 種別だけ、または ID だけが違う判定した行と、書かれない候補
  When  規則に当てはめる
  Then  漏れがないと認めない
```

</details>

<details>
<summary>Scenario: 未判定の行の候補は書く</summary>

```gherkin
@test @refuted @refute_an_unjudged_row_needs_no_write
Scenario: 未判定の行の候補は書く
  Given 未判定の行と同じ組の候補、変更0件
  When  「書き込みの漏れがない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 判定した行の候補は書かなくてよい</summary>

```gherkin
@test @refuted @refute_a_judged_candidate_must_be_written
Scenario: 判定した行の候補は書かなくてよい
  Given 判定した行と同じ組の候補、変更0件
  When  「書き込みの漏れがある」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 見つからない未判定の行をすべて消す変更は正しい</summary>

```gherkin
@test @proved @spot_deleted_stale_rows_hold
Scenario: 見つからない未判定の行をすべて消す変更は正しい
  Given 順番の違う削除、判定した行、最初か最後の候補で見つかった行
  When  規則に当てはめる
  Then  どれも消し残しがないと認める
```

</details>

<details>
<summary>Scenario: 消し残しがあれば正しくない</summary>

```gherkin
@test @proved @spot_a_stale_row_left_behind_fails
Scenario: 消し残しがあれば正しくない
  Given 最初か最後の古い行の削除がない変更と、追加や別の行の削除で代えた変更
  When  規則に当てはめる
  Then  どれも消し残しがないと認めない
```

</details>

<details>
<summary>Scenario: 別の組の候補は、行を残す理由にならない</summary>

```gherkin
@test @proved @spot_another_pairs_candidate_keeps_no_row
Scenario: 別の組の候補は、行を残す理由にならない
  Given 種別だけ、または ID だけが違う候補と、消されない行
  When  規則に当てはめる
  Then  消し残しがないと認めない
```

</details>

<details>
<summary>Scenario: 最後の古い行を見落とさない</summary>

```gherkin
@test @refuted @refute_the_last_stale_row_may_stay
Scenario: 最後の古い行を見落とさない
  Given 最後の古い行の削除がない変更
  When  「消し残しがない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 判定した行は、見つからなくても残す</summary>

```gherkin
@test @refuted @refute_a_judged_stale_row_must_go
Scenario: 判定した行は、見つからなくても残す
  Given 見つからない判定した行、変更0件
  When  「消し残しがある」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 別々の行と候補の変更は重ならない</summary>

```gherkin
@test @proved @spot_separate_changes_hold
Scenario: 別々の行と候補の変更は重ならない
  Given 追加、更新、削除が1件ずつ、番号が同じ行と候補、変更0件か1件
  When  規則に当てはめる
  Then  どれも重なりがないと認める
```

</details>

<details>
<summary>Scenario: 1つの行を2回変えない</summary>

```gherkin
@test @proved @spot_a_row_in_two_changes_fails
Scenario: 1つの行を2回変えない
  Given 1つの行の、削除2回、更新2回、更新と削除
  When  規則に当てはめる
  Then  どれも重なりがないと認めない
```

</details>

<details>
<summary>Scenario: 1つの候補を2回書かない</summary>

```gherkin
@test @proved @spot_a_candidate_in_two_changes_fails
Scenario: 1つの候補を2回書かない
  Given 1つの候補の、追加2回、更新2回、追加と更新
  When  規則に当てはめる
  Then  どれも重なりがないと認めない
```

</details>

<details>
<summary>Scenario: 更新した行を消さない</summary>

```gherkin
@test @refuted @refute_a_row_may_change_twice
Scenario: 更新した行を消さない
  Given 同じ行の更新と削除
  When  「重なりがない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 追加した候補で更新しない</summary>

```gherkin
@test @refuted @refute_a_candidate_may_be_written_twice
Scenario: 追加した候補で更新しない
  Given 同じ候補からの追加と更新
  When  「重なりがない」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 2つの追加は重ならない</summary>

```gherkin
@test @refuted @refute_two_inserts_change_one_row
Scenario: 2つの追加は重ならない
  Given 別々の候補の追加2件
  When  「重なりがある」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ人の候補が2件ある保存は、成功ではない</summary>

```gherkin
@test @proved @spot_a_candidate_listed_twice_is_not_saved
Scenario: 同じ人の候補が2件ある保存は、成功ではない
  Given 同じ人の候補2件をそれぞれ追加してコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 保存済みの人を追加した保存は、成功ではない</summary>

```gherkin
@test @proved @spot_an_insert_of_a_saved_pair_is_not_saved
Scenario: 保存済みの人を追加した保存は、成功ではない
  Given 未判定の行がある人を追加してコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 別の人の行を上書きした保存は、成功ではない</summary>

```gherkin
@test @proved @spot_an_update_of_another_characters_row_is_not_saved
Scenario: 別の人の行を上書きした保存は、成功ではない
  Given 見つからなくなった人の行を、別の人の候補で更新してコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 候補を書かない保存は、成功ではない</summary>

```gherkin
@test @proved @spot_a_candidate_that_is_not_written_is_not_saved
Scenario: 候補を書かない保存は、成功ではない
  Given 行がない人の候補があるのに、変更0件でコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 古い行を残した保存は、成功ではない</summary>

```gherkin
@test @proved @spot_a_stale_row_that_stays_is_not_saved
Scenario: 古い行を残した保存は、成功ではない
  Given 見つからなくなった未判定の行を消さずにコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 古い行を残した保存を認めない</summary>

```gherkin
@test @refuted @refute_stale_row_stays
Scenario: 古い行を残した保存を認めない
  Given 見つからなくなった未判定の行を消さない変更
  When  「保存した内容は決まりに合う」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ候補を2回追加した保存は、成功ではない</summary>

```gherkin
@test @proved @spot_a_candidate_inserted_twice_is_not_saved
Scenario: 同じ候補を2回追加した保存は、成功ではない
  Given 同じ候補を2回追加してコミットした記録で、ほかの決まりには合うもの
  When  規則に当てはめる
  Then  保存した内容は決まりに合わず、Committed は合わない
```

</details>

<details>
<summary>Scenario: 同じ候補の2回の追加は保存できない</summary>

```gherkin
@test @refuted @refute_candidate_is_inserted_twice
Scenario: 同じ候補の2回の追加は保存できない
  Given 同じ候補の追加2件
  When  「保存した内容は決まりに合う」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 読んだ後に同じ組が追加されても1件のまま</summary>

```gherkin
@integration @passed
Scenario: 読んだ後に同じ組が追加されても1件のまま
  Given 読み込みの後で、人が同じ組の行を追加する
  When  候補を保存する
  Then  行は1件で、人が書いた内容のまま
```

</details>

</details>

<details>
<summary>戻り値は実行した操作と一致し、「成功」はコミットできたときだけ返す</summary>

```mermaid
flowchart LR
  l["読み込み"] -->|失敗| a["LoadFailed"]
  l -->|成功| s["選んで保存"]
  s -->|コミットできない| b["SaveFailed"]
  s -->|コミットできた| c["Committed"]
```

**Caption:** Committed は、コミットを確認できたときだけ返ります。

**Formal spec**

[`app/src/candidates.rs:277-291`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L277-L291)

```rust
pub async fn generate_candidates(generator: &mut Generator, product_id: &str) -> (outcome:
    GenerateOutcome)
    ensures
        // 戻り値は実行した操作と一致し、「成功」はコミットできたときだけ返す
        the_generate_outcome_reports_the_steps_that_ran(
            outcome,
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
        ),
```

[`app/src/candidates.rs:151-163`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L151-L163)

```rust
/// CAND-6: 戻り値は実行した操作と一致し、「成功」はコミットできたときだけ返す。
pub open spec fn the_generate_outcome_reports_the_steps_that_ran(
    outcome: GenerateOutcome,
    before: Seq<CandidateStep>,
    after: Seq<CandidateStep>,
    product: Seq<char>,
) -> bool {
    exists|ran: Seq<CandidateStep>|
        {
            &&& after == #[trigger] (before + ran)
            &&& the_generate_steps_of_the_outcome(outcome, ran, product)
        }
}
```

[`app/src/candidates.rs:124-135`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L124-L135)

```rust
/// The outside steps each outcome stands for.
pub open spec fn the_generate_steps_of_the_outcome(
    outcome: GenerateOutcome,
    ran: Seq<CandidateStep>,
    product: Seq<char>,
) -> bool {
    match outcome {
        GenerateOutcome::LoadFailed => ran == seq![CandidateStep::Loaded(product, None)],
        GenerateOutcome::SaveFailed => saved_what_the_rules_allow(ran, product, false),
        GenerateOutcome::Committed => saved_what_the_rules_allow(ran, product, true),
    }
}
```

[`app/src/candidates.rs:137-149`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L137-L149)

```rust
/// One load, then one save of what the rules allow, ending as `committed` says.
pub open spec fn saved_what_the_rules_allow(
    ran: Seq<CandidateStep>,
    product: Seq<char>,
    committed: bool,
) -> bool {
    exists|material: Material, found: Seq<Candidate>, changes: Seq<CandidateChange>|
        what_is_saved_follows_the_candidate_rules(material, found, changes) && ran
            == #[trigger] seq![
            CandidateStep::Loaded(product, Some(material)),
            CandidateStep::Saved(product, material, found, changes, committed),
        ]
}
```

[`app/src/candidates.rs:107-122`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L107-L122)

```rust
/// What one save may write: the candidates the rules choose from what was read, and the writes
/// that bring the saved rows up to them.
pub open spec fn what_is_saved_follows_the_candidate_rules(
    material: Material,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    &&& candidates_follow_the_rules(
        material.hits@,
        material.work_names@,
        material.members@,
        material.has_work,
        found,
    )
    &&& changes_follow_the_candidate_rules(material.stored@, found, changes)
}
```

[`domain/src/candidate.rs:263-275`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L263-L275)

```rust
/// All of the rules for the candidates of one product.
pub open spec fn candidates_follow_the_rules(
    hits: Seq<Hit>,
    work_names: Seq<Span>,
    members: Seq<Member>,
    has_work: bool,
    found: Seq<Candidate>,
) -> bool {
    &&& every_candidate_has_a_usable_hit(hits, work_names, members, has_work, found)
    &&& every_usable_hit_has_its_candidates(hits, work_names, members, has_work, found)
    &&& the_evidence_is_the_strongest(hits, work_names, members, has_work, found)
    &&& no_pair_is_listed_twice(found)
}
```

[`domain/src/candidate.rs:775-786`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L775-L786)

```rust
/// All of the rules for bringing the saved rows up to the candidates.
pub open spec fn changes_follow_the_candidate_rules(
    stored: Seq<StoredCandidate>,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
) -> bool {
    &&& judged_rows_are_left_alone(stored, changes)
    &&& each_change_fits_the_rows(stored, found, changes)
    &&& every_candidate_is_saved(stored, found, changes)
    &&& every_stale_row_is_deleted(stored, found, changes)
    &&& nothing_is_changed_twice(changes)
}
```

[`app/src/candidates.rs:165-194`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L165-L194)

```rust
// TRUSTED: all from one snapshot of the database (candidate_store.rs, matching.rs):
// - The scope of a product with a work: that work and the works related to it (one step of
//   `work_relations`). Characters whose primary work, or a row of `character_works`, is in the
//   scope; the groups of those works; every `group_members` row of those groups. Names looked for:
//   full names, aliases, given names, family names and group names. `work_names` holds every place
//   the name or a nickname of a work in the scope occurs.
// - Without a work: the full name of every character, nothing else; `work_names` and `members` are
//   empty. Names under three characters, which the rules never count there, are left out. The
//   names are read again after each committed import, the only thing that changes them.
// - The product's name and text, line by line. Names and lines are normalized alike (NFKC, white
//   space removed, lower case); a match never crosses lines. Every occurrence is reported,
//   overlaps included, with the registered name, its kind and its character or group, and
//   `on_boundary` and `latin` as `Hit` defines them.
// - `stored`: every saved candidate of the product. `made_from`: what was read.
// The `ensures` states none of this; tests on PostgreSQL and on fixed texts check it
// (tests/candidates.rs), with a Latin name right next to kana among them.
#[verifier::external_body]
pub async fn load_material(generator: &mut Generator, product_id: &str) -> (material: Option<
    Material,
>)
    ensures
        the_material_load_was_recorded(
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
            material,
        ),
        // Note: the spans are in order and the saved rows hold each pair once.
        the_material_is_well_formed(material),
```

[`app/src/candidates.rs:75-82`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L75-L82)

```rust
/// What the adapter promises about what it read.
pub open spec fn the_material_is_well_formed(material: Option<Material>) -> bool {
    match material {
        Some(m) => every_span_is_in_order(m.hits@, m.work_names@)
            && no_two_stored_rows_share_a_pair(m.stored@),
        None => true,
    }
}
```

[`domain/src/candidate.rs:188-194`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L188-L194)

```rust
/// Every span starts no later than it ends.
pub open spec fn every_span_is_in_order(hits: Seq<Hit>, work_names: Seq<Span>) -> bool {
    &&& forall|i: int|
        0 <= i < hits.len() ==> (#[trigger] hits[i]).span.start <= hits[i].span.end
    &&& forall|i: int|
        0 <= i < work_names.len() ==> (#[trigger] work_names[i]).start <= work_names[i].end
}
```

[`domain/src/candidate.rs:677-682`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/domain/src/candidate.rs#L677-L682)

```rust
/// The database keeps one row for each pair.
pub open spec fn no_two_stored_rows_share_a_pair(stored: Seq<StoredCandidate>) -> bool {
    forall|i: int, j: int|
        0 <= i < stored.len() && 0 <= j < stored.len() && (#[trigger] stored[i]).group == (
        #[trigger] stored[j]).group && stored[i].subject@ == stored[j].subject@ ==> i == j
}
```

[`app/src/candidates.rs:84-92`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L84-L92)

```rust
/// The load was recorded with the product asked for and what was read.
pub open spec fn the_material_load_was_recorded(
    before: Seq<CandidateStep>,
    after: Seq<CandidateStep>,
    product: Seq<char>,
    material: Option<Material>,
) -> bool {
    after == before.push(CandidateStep::Loaded(product, material))
}
```

[`app/src/candidates.rs:218-247`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L218-L247)

```rust
// TRUSTED: in one transaction, writes the changes of this product, each with
// the term, kind and field of `material.hits[found[..].hit]`, and records `material.made_from` as it
// is, reading nothing again. It never writes the judgement columns. An insert whose pair got a row
// meanwhile does nothing, and updates and deletes touch only rows that still have no judgement, so
// what a person decides between the load and the save stays. When another making of the same
// product was saved in between, it writes nothing and returns false. It returns true only when the commit
// was confirmed; false after a lost answer to COMMIT leaves the outcome unknown (candidate_store.rs).
// The `ensures` states none of this; tests on PostgreSQL check it (tests/candidates.rs).
#[verifier::external_body]
pub async fn save_candidates(
    generator: &mut Generator,
    product_id: &str,
    material: &Material,
    found: &Vec<Candidate>,
    changes: &Vec<CandidateChange>,
) -> (committed: bool)
    requires
        // Only what the rules choose is saved.
        what_is_saved_follows_the_candidate_rules(*material, found@, changes@),
    ensures
        the_candidate_save_was_recorded(
            old(generator).steps(),
            final(generator).steps(),
            product_id@,
            *material,
            found@,
            changes@,
            committed,
        ),
```

[`app/src/candidates.rs:94-105`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L94-L105)

```rust
/// The save was recorded with what it wrote and whether it was committed.
pub open spec fn the_candidate_save_was_recorded(
    before: Seq<CandidateStep>,
    after: Seq<CandidateStep>,
    product: Seq<char>,
    material: Material,
    found: Seq<Candidate>,
    changes: Seq<CandidateChange>,
    committed: bool,
) -> bool {
    after == before.push(CandidateStep::Saved(product, material, found, changes, committed))
}
```

**Tests**

<details>
<summary>Scenario: 結果は、実行した読み込みと保存に合う</summary>

```gherkin
@test @proved @spot_the_outcome_matches_the_steps
Scenario: 結果は、実行した読み込みと保存に合う
  Given 読み込みに失敗した記録、保存に失敗した記録、コミットできた記録
  When  戻り値の条件を調べる
  Then  順に LoadFailed、SaveFailed、Committed だけが合う
  And   ほかの2つの戻り値は、どの記録にも合わない
```

</details>

<details>
<summary>Scenario: コミットできなければ成功ではない</summary>

```gherkin
@test @refuted @refute_failed_candidate_commit_is_a_success
Scenario: コミットできなければ成功ではない
  Given 保存に失敗した記録
  When  Committed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: コミットできたら保存の失敗ではない</summary>

```gherkin
@test @refuted @refute_commit_is_a_failed_save
Scenario: コミットできたら保存の失敗ではない
  Given コミットできた記録
  When  SaveFailed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 読み込みに失敗したら成功ではない</summary>

```gherkin
@test @refuted @refute_failed_load_is_a_success
Scenario: 読み込みに失敗したら成功ではない
  Given 読み込みに失敗した記録
  When  Committed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: コミットできたら読み込みの失敗ではない</summary>

```gherkin
@test @refuted @refute_commit_is_a_failed_load
Scenario: コミットできたら読み込みの失敗ではない
  Given コミットできた記録
  When  LoadFailed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 0件でも、コミットできたときだけ成功</summary>

```gherkin
@test @proved @spot_finding_nothing_is_a_success_only_when_committed
Scenario: 0件でも、コミットできたときだけ成功
  Given 一致が0件で、コミットできた記録、コミットできない記録、保存していない記録
  When  戻り値の条件を調べる
  Then  順に、Committed が合い、SaveFailed が合い、どの戻り値も合わない
```

</details>

<details>
<summary>Scenario: 0件でも、保存しなければ成功ではない</summary>

```gherkin
@test @refuted @refute_nothing_found_needs_no_commit
Scenario: 0件でも、保存しなければ成功ではない
  Given 一致が0件で、保存していない記録
  When  Committed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 前の実行のコミットは、今回の成功ではない</summary>

```gherkin
@test @proved @spot_an_earlier_commit_is_not_this_runs_success
Scenario: 前の実行のコミットは、今回の成功ではない
  Given 前の実行がコミットした後で、今回は読み込みに失敗した記録、何もしない記録、コミットできた記録
  When  戻り値の条件を調べる
  Then  順に、LoadFailed が合い、どの戻り値も合わず、Committed が合う
```

</details>

<details>
<summary>Scenario: 前のコミットを今回の成功にしない</summary>

```gherkin
@test @refuted @refute_earlier_commit_is_a_success
Scenario: 前のコミットを今回の成功にしない
  Given 前の実行がコミットし、今回は何もしない記録
  When  Committed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 別の商品の操作は、この商品の結果ではない</summary>

```gherkin
@test @proved @spot_another_products_steps_are_not_reported
Scenario: 別の商品の操作は、この商品の結果ではない
  Given 別の商品を読んだ記録と、別の商品に保存した記録
  When  戻り値の条件を調べる
  Then  読み込みの失敗、保存の失敗、コミットのどれも、この商品の結果に合わない
```

</details>

<details>
<summary>Scenario: 別の商品のコミットを成功にしない</summary>

```gherkin
@test @refuted @refute_other_products_commit_is_a_success
Scenario: 別の商品のコミットを成功にしない
  Given 別の商品を読んで、その商品にコミットした記録
  When  この商品の Committed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 読んだ内容と違う保存は、結果に合わない</summary>

```gherkin
@test @proved @spot_a_save_of_something_else_is_not_reported
Scenario: 読んだ内容と違う保存は、結果に合わない
  Given 読んだものと別の内容を保存した記録と、見つけた候補を捨てて0件を保存した記録
  When  戻り値の条件を調べる
  Then  コミットできてもできなくても、Committed と SaveFailed は合わない
```

</details>

<details>
<summary>Scenario: 候補を捨てた保存を成功にしない</summary>

```gherkin
@test @refuted @refute_dropped_candidate_is_a_success
Scenario: 候補を捨てた保存を成功にしない
  Given 見つけた候補を捨てて0件をコミットした記録
  When  Committed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: やり直してコミットしたら、失敗ではない</summary>

```gherkin
@test @proved @spot_a_commit_after_a_failed_try_is_not_a_failure
Scenario: やり直してコミットしたら、失敗ではない
  Given 1回目の保存に失敗し、2回目でコミットした記録
  When  戻り値の条件を調べる
  Then  SaveFailed と LoadFailed は合わない
```

</details>

<details>
<summary>Scenario: やり直してコミットしたものを、失敗にしない</summary>

```gherkin
@test @refuted @refute_commit_after_a_failed_try_is_a_failure
Scenario: やり直してコミットしたものを、失敗にしない
  Given 1回目の保存に失敗し、2回目でコミットした記録
  When  SaveFailed が合うと主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 読んだ内容の正しい形</summary>

```gherkin
@test @proved @spot_a_well_formed_material
Scenario: 読んだ内容の正しい形
  Given 読めなかった場合、空の内容、長さ0の位置と同じ ID の団体とキャラクターを含む内容
  When  規則に当てはめる
  Then  どれも正しい形と認める
```

</details>

<details>
<summary>Scenario: 逆の一致を含む内容は正しくない</summary>

```gherkin
@test @proved @spot_a_reversed_hit_is_not_well_formed
Scenario: 逆の一致を含む内容は正しくない
  Given 2件目の一致だけ、終わりが始まりより前の内容
  When  規則に当てはめる
  Then  正しい形と認めない
```

</details>

<details>
<summary>Scenario: 逆の作品名を含む内容は正しくない</summary>

```gherkin
@test @proved @spot_a_reversed_work_name_is_not_well_formed
Scenario: 逆の作品名を含む内容は正しくない
  Given 2件目の作品名だけ、終わりが始まりより前の内容
  When  規則に当てはめる
  Then  正しい形と認めない
```

</details>

<details>
<summary>Scenario: 同じ組が2行ある内容は正しくない</summary>

```gherkin
@test @proved @spot_a_pair_saved_twice_is_not_well_formed
Scenario: 同じ組が2行ある内容は正しくない
  Given 同じキャラクターが2行、または同じ団体が2行の内容
  When  規則に当てはめる
  Then  どちらも正しい形と認めない
```

</details>

<details>
<summary>Scenario: 逆の一致を読んだ内容として認めない</summary>

```gherkin
@test @refuted @refute_reversed_hit_is_well_formed
Scenario: 逆の一致を読んだ内容として認めない
  Given 終わりが始まりより前の一致を含む内容
  When  「正しい形」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 逆の作品名を読んだ内容として認めない</summary>

```gherkin
@test @refuted @refute_reversed_work_name_is_well_formed
Scenario: 逆の作品名を読んだ内容として認めない
  Given 終わりが始まりより前の作品名を含む内容
  When  「正しい形」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 同じ団体の2行を認めない</summary>

```gherkin
@test @refuted @refute_pair_saved_twice_is_well_formed
Scenario: 同じ団体の2行を認めない
  Given 同じ団体が2行の内容
  When  「正しい形」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 読み込みは、商品と読んだ内容を記録する</summary>

```gherkin
@test @proved @spot_a_load_is_recorded_with_what_was_read
Scenario: 読み込みは、商品と読んだ内容を記録する
  Given 読めた記録と読めなかった記録に、別の商品や別の内容を当てた場合
  When  規則に当てはめる
  Then  頼んだ商品と読んだ内容だけが合う
```

</details>

<details>
<summary>Scenario: 読み込みは記録を1つだけ足す</summary>

```gherkin
@test @proved @spot_a_load_adds_one_step_to_the_history
Scenario: 読み込みは記録を1つだけ足す
  Given 1つ足した記録、足さない記録、2つ足した記録、前の記録が変わった記録、保存を足した記録
  When  規則に当てはめる
  Then  1つ足した記録だけが合う
```

</details>

<details>
<summary>Scenario: 読み込みを別の商品で記録しない</summary>

```gherkin
@test @refuted @refute_load_is_recorded_for_another_product
Scenario: 読み込みを別の商品で記録しない
  Given 商品1を読んだ記録
  When  「商品2の読み込みの記録」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 記録のない読み込みを認めない</summary>

```gherkin
@test @refuted @refute_load_leaves_no_record
Scenario: 記録のない読み込みを認めない
  Given 読み込みの前と同じ記録
  When  「読み込みの記録がある」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 保存は、書いた内容と結果を記録する</summary>

```gherkin
@test @proved @spot_a_save_is_recorded_with_what_it_wrote
Scenario: 保存は、書いた内容と結果を記録する
  Given 商品、読んだ内容、候補、変更、コミットの成否の1つだけを変えた記録
  When  規則に当てはめる
  Then  すべて同じ記録だけが合う
```

</details>

<details>
<summary>Scenario: 保存は記録を1つだけ足す</summary>

```gherkin
@test @proved @spot_a_save_adds_one_step_to_the_history
Scenario: 保存は記録を1つだけ足す
  Given 1つ足した記録、足さない記録、2つ足した記録、前の記録が変わった記録、読み込みを足した記録
  When  規則に当てはめる
  Then  1つ足した記録だけが合う
```

</details>

<details>
<summary>Scenario: 失敗した保存を、コミットとして記録しない</summary>

```gherkin
@test @refuted @refute_failed_save_is_recorded_as_committed
Scenario: 失敗した保存を、コミットとして記録しない
  Given コミットできない保存の記録
  When  「コミットできた保存の記録」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 変更の一部を記録から落とさない</summary>

```gherkin
@test @refuted @refute_save_record_drops_a_change
Scenario: 変更の一部を記録から落とさない
  Given 追加と削除を書いた保存の記録
  When  「追加だけの保存の記録」と主張する
  Then  Verus は主張を拒否する
```

</details>

<details>
<summary>Scenario: 団体、メンバー、追加、更新、削除がそろった保存は成功</summary>

```gherkin
@test @proved @spot_a_group_and_every_kind_of_change_are_saved
Scenario: 団体、メンバー、追加、更新、削除がそろった保存は成功
  Given 団体とメンバーとキャラクターの候補、判定した行、更新、追加、削除を、決まりどおりに保存してコミットした記録
  When  規則に当てはめる
  Then  保存した内容は決まりに合う
  And   Committed が合う
```

</details>

<details>
<summary>Scenario: 保存に失敗したら成功を返さない</summary>

```gherkin
@integration @passed
Scenario: 保存に失敗したら成功を返さない
  Given 保存の途中でエラーになる DB
  When  候補を生成する
  Then  SaveFailed が返る
  And   候補の行は元のまま
```

</details>

<details>
<summary>Scenario: 0件でも保存して記録する</summary>

```gherkin
@integration @passed
Scenario: 0件でも保存して記録する
  Given 名前が1つも一致しない商品
  When  候補を生成する
  Then  Committed が返り、0件と記録される
```

</details>

<details>
<summary>Scenario: 変わった商品だけを作り直す</summary>

```gherkin
@integration @passed
Scenario: 変わった商品だけを作り直す
  Given 候補を作った後で、名前が変わった商品と、何も変わらない商品
  When  もう一度 `worker generate-candidates` を実行する
  Then  名前が変わった商品だけを作り直す
```

</details>

</details>

# Glossary

<details>
<summary>Glossary</summary>

Shared vocabulary for humans and agents.

## 候補生成

**候補**:
商品に関係がありそうなキャラクターか団体と、その根拠の一致。

**一致**:
登録した名前が、商品の文章の中に現れた1か所。

**範囲**:
作品が付いた商品で、名前を探す作品の集まり。主な作品と関連作品。

**the_generate_outcome_reports_the_steps_that_ran**:
戻り値が、実行した読み込みと保存に合うこと。

**the_generate_steps_of_the_outcome**:
戻り値ごとの、実行したはずの操作。

**saved_what_the_rules_allow**:
1回読み、決まりに合う内容を1回保存したこと。

**what_is_saved_follows_the_candidate_rules**:
保存する候補と変更が、決まりに合うこと。

**candidates_follow_the_rules**:
候補が、CAND-1、2、3、5 の決まりに合うこと。

**changes_follow_the_candidate_rules**:
行への変更が、CAND-4、5 の決まりに合うこと。

**every_candidate_has_a_usable_hit**:
どの候補にも、数える一致があること。

**every_usable_hit_has_its_candidates**:
数える一致が指すものが、すべて候補にあること。

**the_evidence_is_the_strongest**:
根拠より強い一致がないこと。

**no_pair_is_listed_twice**:
候補に同じ組が2回ないこと。

**judged_rows_are_left_alone**:
判定した行への変更がないこと。

**each_change_fits_the_rows**:
追加は新しい組、更新は同じ組、削除は候補にない組であること。

**every_candidate_is_saved**:
判定した行の組を除き、すべての候補を書くこと。

**is_saved_or_judged**:
1つの候補を書く変更があるか、その組を人が判定済みであること。

**every_stale_row_is_deleted**:
候補にない未判定の行を、すべて消すこと。

**nothing_is_changed_twice**:
1つの行と1つの候補が、2つの変更に現れないこと。

**is_usable**:
数える一致であること。区切り、長い名前、作品の決まりに合う。

**stands_as_a_word**:
区切りの決まりに合うこと。4文字以上の日本語の語は、区切りがなくてもよい。

**longest_term_needing_boundary**:
区切りが要る語の最大の長さ。3。

**shortest_name_without_a_work**:
作品がない商品で探すフルネームの最短の長さ。3。

**length_of**:
一致の文字数。

**inside_a_longer_name**:
数える区切りを持つ、より長い一致に含まれること。

**strictly_inside**:
同じ行の中で完全に含まれ、より短いこと。

**part_of_a_work_name**:
作品名の一部に当たること。

**supports**:
一致が、そのキャラクターか団体を指すこと。団体の一致はメンバーも指す。

**is_member**:
キャラクターが団体のメンバーであること。

**is_listed**:
組が候補にあること。

**strength**:
一致の強さ。小さいほど強い。

**kind_rank**:
名前の種類の順位。フルネームが0、団体が4。

**same_pair**:
行と候補が、同じキャラクターか団体であること。

**written**:
変更が書く候補の番号。

**touched**:
変更が触る行の番号。

**the_material_is_well_formed**:
読んだ一致の位置が正しく、保存済みの組が1件ずつであること。

**every_span_is_in_order**:
どの位置も、始まりが終わりより後でないこと。

**no_two_stored_rows_share_a_pair**:
保存済みの行に、同じ組が2つないこと。

**the_material_load_was_recorded**:
読み込みが記録に足されたこと。

**the_candidate_save_was_recorded**:
保存が記録に足されたこと。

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

- 1つの商品は、複数の**候補**を持ちます。1つの候補は、1つの**一致**を根拠にします。

## Flagged ambiguities

- 「一致」は、判定に使う前の生の出現も指します。決まりに合うものは「数える一致」と呼びます。

## Trusted Computing Base

**load_material** *(assumed)*:
DB の同じ時点から、範囲の名前の一致をすべて返し、正規化と区切りを正しく判定します。一括検索、Sudachi、SQL を含みます。 → [`load_material`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L182)

**save_candidates** *(assumed)*:
変更を1つのトランザクションで書きます。判定の列と判定した行は書きません。 → [`save_candidates`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L227)

**Generator** *(assumed)*:
外への操作は、この型を通る操作だけです。操作の記録は証明の中にだけあります。 → [`Generator`](https://github.com/blue-jam/rainbowshoes-v2/blob/548c384d5ca3de0475e4420cda5422bedb42f9d3/crates/app/src/candidates.rs#L63)

</details>
