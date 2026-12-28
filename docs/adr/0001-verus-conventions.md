# ADR 0001: Verus のコードの書き方

日付: 2026-12-29 / 状態: 採用

## 決定

1. `requires` と `ensures` の各項は、名前付きの spec 関数の呼び出しだけにする。名前は「何を保証するか」を表し、日本語の説明と計画書の ID を付ける。仕様を読んで承認する人が、式を解読せずに内容を判断できるようにするため。`assume_specification` にも同じ規則を適用する。
2. serde、utoipa、sqlx の derive を付ける型は、`verus!` の中に置き、`#[verifier::external_derive]` を付ける。
3. 自分の crate の型を `external_type_specification` で宣言しない。
4. 外部の crate の型と関数の仕様は、各 crate の `src/verus_specs.rs` だけに書く。上流の crate の仕様は下流でも有効になる。
5. axum のハンドラーの引数はパターンで分解せず、`db: State<Db>` のように受けて `db.0` で取り出す。
6. `#[utoipa::path]` の上には `// TRUSTED:` を書く(マクロが作る型の `Clone` が信頼の対象になる)。

## 理由

2026-12-29 の実験で、次が分かった([技術確認の記録](../m0-tech-checks.md))。

- `verus!` の中で serde の derive をそのまま使うと、検証が失敗する。
- derive の付いた型を `external_type_specification` で宣言すると、`cargo verus verify` は通るが、PDD Kit の trust gate の `--no-cheating` 検査が失敗する。
- trust gate は、外部の型の仕様が `verus_specs.rs` の外にあると失敗する。
