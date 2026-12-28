# M0 の技術確認

実施日: 2026-12-29。手元の Mac(arm64)で実行した。CI の Verus の手順は、Ubuntu 24.04 ではなく Debian trixie(amd64)のコンテナで再現した。

## Verus 0.2026.11.29.f823b28

PDD Kit を 0.0.18 から 0.0.20 に更新した。固定されている Verus と Rust(1.100.0)の版は変わらない。

| 確認 | 結果 |
| --- | --- |
| sqlx を使うアダプタ(`query!` を含む) | `external_body` で囲めば検証できる。trust gate にはオフラインのクエリ情報(`.sqlx`)が必要 |
| serde、utoipa、sqlx の derive を付けた型 | `verus!` の中では `#[verifier::external_derive]` が必要 |
| `#[utoipa::path]` を付けた axum ハンドラー | 検証できる。OpenAPI にも出力される。生成される型に `// TRUSTED:` が必要 |
| crate をまたぐ仕様の参照 | 使える。外部の型の仕様も下流に引き継がれる |
| 条件を破ったコード(丸めを外すなど) | 検証が失敗する |
| trust gate | 上の構成で `trust account: justified` |

書き方の決まりは [ADR 0001](adr/0001-verus-conventions.md) にまとめた。

GitHub の runner では rustup の Rust が使われるので、trust gate のために `rust-src` コンポーネントを追加する(rustup のないコンテナでの再現では分からなかった)。

trust gate は、ビルドに影響する環境変数と PATH も検査する。手元で `C_INCLUDE_PATH` などを設定している場合や、`cargo-sqlx` を標準外の場所に置いている場合は失敗する。

## Sudachi

| 確認 | 結果 |
| --- | --- |
| analysis-sudachi 3.6.0 が OpenSearch 3.5.0 で動くか | 動く。analysis-icu と一緒に読み込めた |
| ユーザー辞書を再起動なしで反映できるか | **できる。ただし別名のファイルと新しい索引が必要** |
| sudachi.rs 0.7.0 | Rust 1.100.0 でビルドでき、V1 辞書で解析できる。**ただし公式プラグインと辞書を共有できない** |
| sudachi.rs 0.6.11 | ビルドでき、V0 辞書で解析できる。作ったユーザー辞書はプラグインでも読める |

ユーザー辞書の反映で試した方法:

| 方法 | 反映 |
| --- | --- |
| 同じファイルを上書きして、新しい索引を作る | されない |
| 既存の索引を close / open する | されない |
| `_plugins/_refresh_search_analyzers` | されない |
| **別名のファイルを置き、それを指定した新しい索引を作る** | される。古い索引はそのまま動く |

プラグインは辞書を設定(ファイルパス)ごとにキャッシュする。辞書を更新するときは、版を付けた別名で保存し、新しい索引を作ってエイリアスを切り替える。使用中の索引が参照する辞書ファイルは消さない。キャッシュは解放されないので、M4 で繰り返し更新したときのメモリを測る。

sudachi.rs 0.7.0 と 0.6.11 の版の選び方は [ADR 0002](adr/0002-sudachi-versions.md)。

辞書の配布サーバーは HTTPS に対応していないので、イメージのビルドではチェックサムを固定して取得する。

## 版の組み合わせ

| 組み合わせ | 結果 |
| --- | --- |
| Next.js 16.5.3 + TypeScript 7.1.2 | ビルドと型検査ができる |
| openapi-typescript 7.13.0 + TypeScript 7 | **実行できない**(TypeScript 7 には、使っている API がない)。@hey-api/openapi-ts 0.99.0 も同じ |
| 対処 | 型生成だけを、TypeScript 5.9.3 を持つ `apps/web/codegen` に分けた |
| opensearch crate 2.4.0 + OpenSearch 3.5.0 | **未確認**。M0 には OpenSearch を呼ぶコードがない。M4 の結合テストで確認する |
| sqlx 0.9.1 + PostgreSQL 18 | 接続、`query!`、マイグレーションが動く |
| axum 0.8.9 + utoipa 6.0.0 + utoipa-axum 0.3.0 | 動く |

## 本番構成のローカル確認

`deploy/compose.yaml` を arm64 でビルドして起動し、5サービスがすべて healthy になった。起動直後のメモリ使用量:

| サービス | 使用量 / 上限 |
| --- | --- |
| OpenSearch(ヒープ 2GB) | 2.5GB / 4GB |
| web | 55MB / 768MB |
| PostgreSQL | 33MB / 1.5GB |
| api | 3MB / 256MB |
| worker(ジョブなし) | 2MB / 2GB |
