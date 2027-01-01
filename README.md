# rainbowshoes v2

好きなキャラクターのグッズを探すサービスです。Rust、Next.js、OpenSearch で作り直しています。いまは土台だけで、機能はありません。

- 計画: [docs/PLAN.md](docs/PLAN.md)
- 判断の記録: [docs/adr](docs/adr)
- デプロイ: [docs/deploy.md](docs/deploy.md)
- 証明している仕様: [plans](plans)

## 必要なもの

- Docker
- Rust 1.100.0(`rust-toolchain.toml` で自動選択)
- Node.js 26、pnpm 12
- 証明する場合は [PDD Kit](https://github.com/githubnext/pdd-kit) 0.0.20

## 開発

```bash
docker compose up -d --wait
export DATABASE_URL=postgres://rainbowshoes:rainbowshoes@localhost:5432/rainbowshoes
export ADMIN_BASIC_USER=reviewer
export ADMIN_BASIC_PASSWORD=local-admin-password-only
cargo run --bin api
cargo run --bin worker
cd apps/web && pnpm install && pnpm dev
```

API と Web の起動時に、同じ管理者資格情報を両方のプロセスに渡します。ユーザー名は空欄と `:` を含む値を拒否し、パスワードは Unicode で 20 文字以上必要です。開発用の値で `http://127.0.0.1:3000/admin` にアクセスできます。開発環境で `ADMIN_ALLOWED_ORIGIN` を省略するとリクエスト先のオリジンを使い、`API_INTERNAL_URL` は `http://127.0.0.1:8080` になります。

worker はマスタがないと、起動してすぐ取り込みを始めます。Wikipedia のダンプ(約 4.8 GB)を受信するので、通信量に注意してください。1回だけ実行する場合は `cargo run --bin worker import-masters` です。失敗や中断の後24時間は、worker は自動では始めません。

取り込みを繰り返し確かめる場合は、保存したダンプを手元の HTTP サーバーで配り、`MASTERS_DUMP_URL` で指定します。

候補生成には Sudachi の辞書が要ります。[配布元](http://sudachi.s3-website-ap-northeast-1.amazonaws.com/sudachidict/sudachi-dictionary-20261015-core.zip)から取得して展開し、`SUDACHI_DICTIONARY` に `system_core.dic` のパスを指定します(SHA-256 は `deploy/api.Dockerfile` にあります)。指定がないと、worker は候補を作りません。1回だけ実行する場合は `cargo run --bin worker generate-candidates` です。

5432 番が使用中なら、`POSTGRES_PORT=15432 docker compose up -d` のように変えて、`DATABASE_URL` も合わせます。

## 検査

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                 # PostgreSQL と SUDACHI_DICTIONARY が必要
cargo deny check
cd apps/web && pnpm lint && pnpm typecheck && pnpm test && pnpm build && pnpm e2e
```

### 証明

```bash
pdd-kit tool verus install             # 初回だけ
eval "$(pdd-kit tool env)"
node .github/pdd-kit/trust-gate.mjs verus --crate crates/domain
node .github/pdd-kit/trust-gate.mjs verus --crate crates/app
```

`requires` と `ensures` の書き方は [ADR 0001](docs/adr/0001-verus-conventions.md) に従います。

### 生成物

- SQL を変えたら `cargo sqlx prepare --workspace` を実行し、`.sqlx` をコミットする(sqlx-cli 0.9.1)。
- API を変えたら `apps/web` で `pnpm generate:api` を実行する。
- PDD Kit を更新したら `pdd-kit tool verus trust-gate` を実行し、CI の版とコマンドも合わせる。

## コミットしないもの

秘密情報、通販サイトの HTML と画像、外部のデータ、学習データ。テストの fixture は、構造だけを再現した自作の HTML にします。

## ライセンス

UNLICENSED です。利用、改変、再配布を許諾しません。[LICENSE](LICENSE) を参照してください。
