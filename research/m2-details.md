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
- レビュー担当は、4つの本体を試作して、契約を変えずに証明できることを確かめた(試作はリポジトリに入れていない)。

## 検査の記録

2026-12-30、手元で実行。本体は planning stub で、**証明していません**。

| 検査 | 結果 |
| --- | --- |
| domain と app の `cargo verus verify` | エラー0 |
| trust gate | 両方 justified |
| 仕様の変異テスト | domain 55件、app 40件をすべて検出 |
| `cargo clippy -D warnings`、`cargo test --workspace` | 成功 |
| 独立レビュー | 未合格(5回目は Claude 承認、GPT 不承認) |

## 残っている指摘(GPT、5回目)

| 指摘 | 扱い |
| --- | --- |
| 試した記録と取り消しに契約がない | 呼び出し側の仕事としてテストで確かめる |
| 取得できなかった理由が結果で区別されず、拒否での停止が契約から追えない | 停止は既存の `ShopClient` が記録し、次の選択が読む。テストで確かめる |
| 取得と保存の中身を `ensures` が述べない | 信頼する部分。コメントに約束を書き、テストで確かめる |
| 上限を呼び出し側が渡す | ループが `ShopClient` と同じ値を渡すことをテストで確かめる |
