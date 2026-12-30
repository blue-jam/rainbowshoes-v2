# M2: 詳細ページの調査

計画: [詳細の取得](../plans/m2-details.md)、[次のページの選択](../plans/m2-next-page.md)。一覧の調査は [m2-sites.md](m2-sites.md) にあります。

## 観察

2026-12-30 に `https://amnibus.com/products/detail/132974` を1回だけ取得しました。取得した HTML はリポジトリに入れていません。**ほかの商品のページの作りは未確認です。**

| 見たもの | 内容 |
| --- | --- |
| 説明の欄 | `div.detailNote`。中に、本文の `section`、`div.detailSpec`(素材と容量)、`div.detailSupplement`(定型の注意書き)、特典の `section.detailPresent` と `div.detail-spec`、会社の欄 `div.detailCompany` |
| 商品 ID | `<meta property="og:url">` の URL の末尾 |
| JSON-LD | `Product` の説明は145文字で切れているため使わない |
| 確認画面の語 | 保存したページにはなかった |

観察から決めたこと(案): 会社の欄を除いた全体を読み、ブロック要素ごとに1行にします。定型の注意書きは、特典の条件が書かれる可能性があるので残します。

## Proof strategy

- `can_save_text` と `next_read` は純粋な関数として本体を証明する。
- `crawl_detail` と `choose_next_page` は、外への操作を `external_body` のアダプタに閉じ込め、ゴースト値の記録で順序と回数を述べて、本体を証明する。
- アダプタの中身(HTTP、HTML の読み取り、SQL)は結合テストで確かめる。
- 契約(`requires`、`ensures`、spec 関数)は、承認された `61d67b7` から変えていない。

## 検査の記録

2026-12-30、手元で実行。`can_save_text`、`next_read`、`crawl_detail`、`choose_next_page` の本体を証明しました。

| 検査 | 結果 |
| --- | --- |
| domain の `cargo verus verify --fwd-verus-args-to roots --tests` | 79件、エラー0 |
| app の `cargo verus verify --fwd-verus-args-to roots --lib --profile test` | 36件と33件、エラー0 |
| `pdd-kit tool verus trust` | 両方 justified。`assume` と `admit` はなし |
| `cargo test --workspace`、`cargo clippy -D warnings`、`cargo sqlx prepare --check` | 成功 |
| domain のコードの変異テスト | 52件中49件を検出、生き残り0件。3件は `use` 文の書き換えで判定の対象外 |
| app の `detail.rs` のコードの変異テスト(検査は上の app のコマンド) | 17件中11件を検出。残り6件は証明の対象外の関数にあり、手で当てると6件とも `tests/detail.rs` が検出した |

## 敵対的な確認

[検証の進め方](../docs/verification.md) に従い、作者と同じモデル(Claude Sonnet 5.6)の別のエージェント1つに、毎回新しく頼みました。別系統のモデルは使っていません。各回のエージェントは、検査を自分で実行しました。

| 回 | コミット | 重大な指摘 | 直した内容 |
| --- | --- | --- | --- |
| 1 | `5b0760a` | 会社の欄の前後の行がつながる。順番待ちの間に止まると、送っていないのに1回と数える | 改行を入れる。順番を待ってから記録する |
| 2 | `b376018` | 順番待ちの間に robots.txt の期限が切れると、記録の後でまた待つ | 待ちの中で読み直す |
| 3 | `0a0e2a9` | `template` の中身が読まれる | `template` の中のタグと文章を無視する |
| 4 | `2413ce2` | なし | — |

4回目の後に変えたのは、テストと文書だけです。

直していない指摘は、[計画書](../plans/m2-details.md) の「保証しないこと」に書きました。ほかに次があります。

- 日本時間と UTC の取り違え、待ちの中の robots.txt の読み直しには、時刻を固定できないためテストがない。後者は、期限を一時的に2秒に縮めて手で確かめた。
- `svg` の中の自己終了の `style` などがあると、ページ全体が読めなくなる。
- 1日の上限が0で、その日の記録がまだない DB では、順番待ちが終わらない。上限は1,000で固定している。

## 残っている指摘(GPT、5回目)

| 指摘 | 扱い |
| --- | --- |
| 試した記録と取り消しに契約がない | 呼び出し側の仕事としてテストで確かめる |
| 取得できなかった理由が結果で区別されず、拒否での停止が契約から追えない | 停止は既存の `ShopClient` が記録し、次の選択が読む。テストで確かめる |
| 取得と保存の中身を `ensures` が述べない | 信頼する部分。コメントに約束を書き、テストで確かめる |
| 上限を呼び出し側が渡す | ループが `ShopClient` と同じ値を渡すことをテストで確かめる |
