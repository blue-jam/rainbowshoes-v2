# M3-4: 確認画面と評価データの調査

[索引](__research__.md) · 計画: [M3-4: 確認画面と評価データ](../plans/m3-review.md) · [M3 の全体](../plans/m3-judgement.md)

## 既存実装の確認

| 場所 | 観察 |
| --- | --- |
| `crates/app/src/http.rs` | API ルーターは health 系のみ。`OpenApiRouter` で `utoipa` 生成 |
| `crates/app/src/config.rs` | API 起動時の必須 env 検証がある。管理画面向け env 追加先として一貫 |
| `migrations/20261229000000_masters.sql` | `characters` は主作品 `work_id` と多対多中間テーブル `character_works` を持つ。別名は `character_aliases.name` |
| `migrations/20261230000000_crawl.sql` | `products.work_id` は NULL 許容（作品未付与の商品が存在し得る）。本文 `detail_text` は `offers` にあり複数行になり得る |
| `migrations/20261231000000_candidates.sql` | `product_characters` / `product_groups` は複合主キー `(product_id, character_id)` / `(product_id, group_id)` と `judgement` 列を持つ。`candidate_source` は `detail_text IS NOT NULL ORDER BY created_at, id LIMIT 1` で本文を選択 |
| `crates/app/src/candidate_store.rs` | 自動処理は `judgement IS NULL` 行だけ更新/削除。判定済み行は保持 (CHAR-3 の DB 層)。`added_manually DEFAULT false` 列を追加しても既存 SQL はそのまま動作 |
| `crates/domain/src/candidate.rs` | `plan_candidate_changes` で `judged_rows_are_left_alone`（CHAR-3 のドメイン層）を証明済み |
| `apps/web/app` | 現在はホームと `/healthz` のみ。`/admin` は未実装 |
| `deploy/compose.yaml` | `web` と `api` は内部ネットワークで通信（`http://api:8080`）。公開プロキシ経由で `rainbowshoes.moe` に配置 |

## 仕様差分(3-4で追加するもの)

1. `/admin`（Web）と `/api/v1/admin`（API）の Basic 認証入口と起動時検証・フェイルクローズ。
2. 人手判定 API（承認 / 却下 / 候補外キャラクター検索・追加 / 確認完了）。
3. 確認完了商品のみを解決済みバケット付きで抽出する評価データ経路。
4. 作品バケット（`popular` / `few_shot` / `exclude_from_training`）の決定的な自動分類と手動上書き・解除・分布確認。

## 設計方針

### 認証とクロスサイト書き込み防止・エラー応答

- `ADMIN_BASIC_USER` / `ADMIN_BASIC_PASSWORD` を `ApiConfig`（Rust）および Web（Next.js `instrumentation.ts`）の起動時検証に追加する。
  - `ADMIN_BASIC_USER`: 未設定・空文字・`:` 含む（RFC 7617）で起動失敗。
  - `ADMIN_BASIC_PASSWORD`: 未設定・空文字・Unicode スカラー値数 20 文字未満で起動失敗（Rust は `chars().count()`、TypeScript は UTF-16 `string.length` ではなく `[...password].length` を使用）。
  - `Authorization` の `Basic` スキーム判定は API・Web ともに RFC 9110/7617 準拠で ASCII 大文字小文字無視とし、Base64 デコード後は先頭 `:` のみで分割（`split_once(':')`、パスワード内の `:` を許容）、定数時間比較を行う。TypeScript 側の定数時間比較は長さ不一致時に `RangeError` を投げない方式（Web Crypto `crypto.subtle.digest("SHA-256", ...)` で固定 32 バイト化してから XOR 比較し Edge/Node 両ランタイムで動作させる）を採用する。
- 認証失敗時は `401 Unauthorized` + `WWW-Authenticate: Basic realm="admin"` + RFC 9457 Problem Details を返し、資格情報本体を含まない失敗ログを出力する。
- API 側の `/api/v1/admin` サブルーターは外側から次のミドルウェア順で装着する：
  1. `require_admin_basic_auth(auth: State<AdminBasicAuth>, req: Request, next: Next) -> Response`（`401`、`Db` 非保持、認証成功時のみ `requires basic_credentials_match(...)` 付き `forward_authenticated_admin_request` を呼ぶ）
  2. `require_json_content_type`（`POST`/`PUT` で RFC 9110 に従いメディアタイプ部 `type/subtype` を ASCII 大文字小文字無視で `application/json` と照合し `; charset=utf-8` 等のパラメータを許容、欠落・不正形式・他メディアタイプは `415`、ハンドラー extractor より前で実行。`DELETE` は非単純 CORS メソッドのため `415` 対象外）
- Axum 0.8 標準の `Path` / `Query` / `Json` extractor は失敗時に `text/plain` や `422 Unprocessable Entity` を返すため、カスタム extractor または `RawQuery` / `Bytes` 明示パースを使い、すべての入力不正（不正 UUID・範囲外 `limit`・未知/重複クエリ・`GET /characters` の `query` 以外の空文字パラメータ・不正 JSON・余剰フィールド `deny_unknown_fields`）を必ず `400 Bad Request` (`application/problem+json`) に変換する。なお `docs/PLAN.md` 4 章の `PAGE-1`（件数を 1..100 に丸める）は公開検索/閲覧向けであり、管理 API では誤入力を隠さない厳密 `400`（および評価データ取得の `limit <= 500`）を採用する。
- Web 側は `instrumentation.ts` の起動時検証に加え、`/admin` ミドルウェアでも環境変数が不正な場合は `503 Service Unavailable` (`application/problem+json`、`401` にせずデータも返さない) でフェイルクローズする。
- `/admin` 画面からの動的 GET（検索・ページング等）および変更系リクエストはすべて `/admin` Basic 認証配下の Next.js Route Handler `/admin/api/{path}` を経由し、`.`/`..` 等のパストラバーサルを `400` で拒否したうえで `${API_INTERNAL_URL}/api/v1/admin/{path}`（クエリ文字列維持）へ同一 `Authorization` を 1:1 転送する（compose では `http://api:8080`、ローカル既定 `http://127.0.0.1:8080`）。
- `/admin/api/**` の変更系 (`POST`/`PUT`/`DELETE`) では `Origin` ヘッダー必須とし、`ADMIN_ALLOWED_ORIGIN`（本番 `compose.yaml` で `https://rainbowshoes.moe` を設定、ローカル未設定時のみ `request.nextUrl.origin`）と厳密一致しない場合および欠落時は `403` (`application/problem+json`) を返す。
- エラー評価順は `503(web設定不正) -> 401 -> 403(web) -> 415 -> 400 -> 404 -> 409`（内部障害・DB 失敗時は `500`）とし、API・Web ともに全エラーを RFC 9457 (`application/problem+json`) で返す。

### データ永続化と同時実行制御

- 商品の確認状態は `product_reviews(product_id, status, completed_at, completed_by, updated_at)` へ分離する。
  - `product_id` は `PRIMARY KEY REFERENCES products (id)`、`status IN ('pending', 'completed')`、`completed_by IS NULL OR completed_by <> ''`、`CHECK ((status = 'completed' AND completed_at IS NOT NULL AND completed_by IS NOT NULL) OR (status = 'pending' AND completed_at IS NULL AND completed_by IS NULL))`。
  - マイグレーション後にクローラーが追加する新規商品は `product_reviews` に行がない状態になるため、一覧・詳細は `LEFT JOIN` + `COALESCE(status, 'pending')` で `pending` 扱いとし、`POST /complete` は UPSERT する（クローラー無変更）。
- 候補外追加は `product_characters` に `added_manually boolean NOT NULL DEFAULT false` と `CHECK (NOT added_manually OR (judgement IS NOT NULL AND judgement = 'approved'))` を追加し、`term = characters.name`, `kind = 'full_name'`, `field = 'detail'`, `judgement = 'approved'`, `judged_at = now()`, `added_manually = true` で保存する。M3-6 の再現率評価は確認完了商品の `approved` 集合を正解とし、`added_manually` は UI 表示・取りこぼし分析に使う。
- 評価用作品バケットの手動上書きは `evaluation_buckets(work_id, bucket, updated_by, updated_at)` に保存する（`work_id PRIMARY KEY REFERENCES works (id)`, `bucket IN ('popular', 'few_shot', 'exclude_from_training')`, `updated_by <> ''`）。
- 商品単位の変更系操作（`approve`, `reject`, `POST /characters`, `DELETE /characters/{character_id}`, `POST /complete`）はトランザクション冒頭で `SELECT id FROM products WHERE id = $1 FOR UPDATE` で直列化する。
- `POST /complete` は既に `completed` なら `completed_at`/`completed_by` を変えず即座に `204` を返す。確認完了後にワーカー再生成で未判定候補が追加されても、評価データ抽出は `judgement IS NOT NULL` の行のみ出力するため正解集合は不変。

### 作品バケット自動決定と手動上書き（案A）

- 作品数は数万件規模に増えるため、全作品の手動割当は行わず次の 2 層で決定する：
  1. **手動上書き優先:** `evaluation_buckets` にレコードがある作品は常にその `bucket` (`bucket_source="manual"`) を使う。自動処理は手動上書きを変更しない。
  2. **決定的な自動分類:** `evaluation_buckets` に未登録の作品 (`bucket_source="auto"`) は、`work_id` の 16 バイト（RFC 9562 ビッグエンディアン、`Uuid::as_bytes()`）に対する FNV-1a 64bit（`offset_basis = 0xcbf29ce484222325`, `prime = 0x100000001b3`）の `% 100 < 20` なら `exclude_from_training`、それ以外でその作品の総商品数（`products` 件数、未収録時は 0 扱い）が `>= 20` なら `popular`、未満なら `few_shot` とする。
  3. **作品未付与商品:** `products.work_id IS NULL` の確認完了商品は `bucket=null`, `bucket_source=null` として評価データに含める（クエリフィルタとサマリーキーの呼称は `no_work` に統一）。
- 3 バケットすべてを確認完了時に評価データへ含め、バケット名を付けて返す。バケット解決は検証済み Rust 関数 `resolve_work_bucket` を `GET /evaluation/summary` と `GET /evaluation/records` (`select_evaluation_records_page`) で共用する。
- 現時点で Varium しか商品が少ない場合も 300 件へ水増しせず、確認完了した実商品のみ返す。

### 本文選択と一致語強調レンジ

- 本文 (`detail_text`) は `candidate_source` と同じく `offers.detail_text IS NOT NULL ORDER BY created_at, id LIMIT 1` で選択する（不在時は `null`）。
- 強調レンジ `highlights: [{ field, start, end, term }]` では、`field = "product_name"` が JSON の `name`、`field = "detail"` が JSON の `detail_text` を指し、`start`/`end` は UTF-16 コード単位インデックスの半開区間 `[start, end)` として Next.js (`String.prototype.slice`) と座標系を一致させる。各候補は自身の `field` に対応するテキストのみを検索し、返却要素の `term` は候補の登録語（元の `term`）とする。
- `added_manually = false` の候補について、候補 `term` と対象文字列の双方へ同一の正規化（NFKC 正規化・ASCII 大文字小文字無視・Unicode 空白 `char::is_whitespace` 除去）を適用し、対象文字列側は各元文字の `[utf16_start, utf16_end)` を保持する。正規化後 `term` が非空かつ対象文字列が存在する場合（`field = "detail"` かつ `detail_text = null` の場合は生成しない）に左から貪欲・非重複で全出現箇所を検索し、一致先頭文字の元 `utf16_start` 〜 末尾文字の元 `utf16_end`（NFKC 展開文字は元文字全体へ丸める）へ逆写像したうえで、同一タプルを重複排除して `(field, start, end, term)` 昇順で返す。

### API 形

- カーソルページング API（`GET /products`, `GET /characters`, `GET /evaluation/records`）はすべて `limit + 1` 先読みにより `{ items: [...], next_cursor: "<UUID>" | null }` を返す（後続がなければ `next_cursor = null`）。
- `GET /products?status&cursor&limit`: `status` (`pending`|`completed`, 任意), `cursor` (`product_id` UUID), `limit` (`1..=100`, 既定 50), `product_id ASC`。`candidate_count` はキャラ+団体の総数（手動追加含む）、`unjudged_count` は両テーブルの `judgement IS NULL` 件数。
- `GET /products/{product_id}`: 商品名・本文（`string | null`）・作品・確認状態・候補一覧（`subject`, `subject_type: "character"|"group"`, `name`=`characters.name`/`character_groups.name`, `term`, `kind`, `field`, `judgement`, `judged_at`, `added_manually`、`subject_type ASC, subject ASC`、団体は `added_manually=false`）・強調レンジ。
- `GET /characters?query&work_id&cursor&limit`: `character_id ASC`, `limit` (`1..=100`, 既定 20)。多対多の `works: [{ work_id, work_name }]` (`work_id ASC`) と `aliases` (`name ASC`) を返し、`character_id` ごとに 1 行とする。`query` は空・空白のみなら未指定扱い、非空時は NFKC 正規化・`LIKE` エスケープで `characters.name` / `characters.normalized_name` / `character_aliases.name` を大文字小文字無視検索。`work_id` は主作品または `character_works` で絞り込む。
- `POST /products/{product_id}/candidates/{subject}/approve` / `.../reject`: `Content-Type: application/json`（パラメータ許容）必須、body は 0 バイト（または ASCII 空白除去後空）または余剰フィールドなしの `{}`（`deny_unknown_fields`、それ以外は `400`）。`subject` は `character_id` または `group_id`（万一両テーブルに同一 UUID が存在する破損状態では `409`）。未完了商品の通常候補（`added_manually = false` および団体候補）は `approved <-> rejected` の切り替え・同値再実行とも `204`（誤クリック修正を許可）、手動追加行への `/reject` は `409`（取り消しは `DELETE`）、完了済み商品への実行は同値含め `409`、不存在は `404`。
- `POST /products/{product_id}/characters`: `Content-Type: application/json`（パラメータ許容）必須、body `{"character_id":"<UUID>"}`（`deny_unknown_fields`）。`201` で作成行返却、重複または完了済みは `409`、不存在は `404`、不正入力は `400`。
- `DELETE /products/{product_id}/characters/{character_id}`: 未完了商品の手動追加行 (`added_manually = true`) を取り消して `204`（誤追加の修正用）。自動候補 (`added_manually = false`) または完了済み商品は `409`、不存在は `404`。
- `POST /products/{product_id}/complete`: `Content-Type: application/json`（パラメータ許容）必須、body は 0 バイト（または ASCII 空白除去後空）または余剰フィールドなしの `{}`（`deny_unknown_fields`、それ以外は `400`）。既に `completed` なら非上書きで `204`、未完了時は両テーブルに未判定行があれば `409`、なければ UPSERT で `completed` にして `204`、不存在は `404`。
- `GET /evaluation/summary`: `200/400/401`（未知クエリは `400`）。単一の `REPEATABLE READ READ ONLY` トランザクションで集計し、`completed_total`、確認完了商品のバケット別件数 `by_bucket` (`popular`/`few_shot`/`exclude_from_training`/`no_work`)、`product_count > 0` または手動上書きがある作品のみの分布 `works`（`completed_count DESC, product_count DESC, work_id ASC`）を返す。
- `GET /evaluation/records?cursor&limit&bucket`: 単一の `REPEATABLE READ READ ONLY` トランザクションで読み込み、`product_id ASC`, `limit` (`1..=500`, 既定 100), 任意 `bucket` (`popular`|`few_shot`|`exclude_from_training`|`no_work`) を受ける。確認完了商品のみを解決済み `bucket` / `bucket_source` と各 `*_ids` 配列（UUID 昇順、`approved_character_ids` は `manually_added_character_ids` を包含、`judgement IS NULL` 除外）付きで重複なく返す。
- `PUT /evaluation/buckets/{work_id}`: `Content-Type: application/json`（パラメータ許容）必須、body `{"bucket":"popular"|"few_shot"|"exclude_from_training"}`（`deny_unknown_fields`）、`updated_by = ADMIN_BASIC_USER` で UPSERT（`204/400/401/404/415`）。
- `DELETE /evaluation/buckets/{work_id}`: 手動上書きを解除して自動決定へ戻す（`204/400/401/404`）。

## 形式仕様と証明方針

ADR 0001 に従い、`requires` / `ensures` には名前付き spec 関数の呼び出しのみを書き、`#[utoipa::path]` を付与するハンドラーにはルール 6 に従い `// TRUSTED:` コメントを付ける。

1. **BASIC-1 (`crates/app/src/admin.rs::require_admin_basic_auth`)**:
   - 実ミドルウェア関数に `unauthorized_request_returns_401_without_forwarding` と `authorized_request_is_forwarded` を付与する。
   - `forward_authenticated_admin_request`（`// TRUSTED:` 付き `external_body`）に `requires basic_credentials_match(req, *auth)` を付け、ミドルウェア自身に `Db` を渡さないことで、未認証時に確認用ハンドラー・DB へ一切到達しないことを証明する。
2. **REVIEW-1 (`crates/domain/src/review.rs::resolve_work_bucket`, `select_evaluation_records_page` および `crates/app/src/admin.rs::get_evaluation_records`, M3-4 ローカル不変条件)**:
   - 確認完了限定・手動上書き優先のバケット解決・任意フィルタ・`product_id ASC`・重複なし・`next_cursor` 整合を `resolve_work_bucket` / `select_evaluation_records_page` で証明し、`get_evaluation_records(state: State<AdminAppState>, query: RawQuery)` ハンドラー本体も `state.0` の DB スナップショットと応答を結び付けて `verus!` 内で検証する。
3. **CHAR-3 (`crates/domain/src/candidate.rs::plan_candidate_changes` / `crates/app/src/candidates.rs::generate_candidates` / `crates/app/src/candidate_store.rs::save`, 既存維持)**:
   - 既存の `judged_rows_are_left_alone` および `candidate_store::save` 契約を維持し、管理確認 API からは自動候補再生成を一切呼ばない。

※ 利用者の「実装前に計画のレビューと承認を取る」指示に従い、`docs/verification.md` 手順 5〜10（実コード空スケルトン・`pdd_spot` / `pdd_refute`・`pdd-kit tool verus mutate` / `spec-quality`）は承認後の実装フェーズ冒頭で実行し、その時点でリンクを実コードコミットへ更新する。

## 信用境界

| 境界 | 信用する理由 | 検証で補うもの |
| --- | --- | --- |
| Axum ヘッダー解析・ミドルウェア適用順序・`forward_authenticated_admin_request` | ライブラリの HTTP 仕様と薄い転送アダプタ | API 統合テストで `401 -> 415 -> 400` 分岐・`WWW-Authenticate`・RFC 9457 確認 |
| Base64 デコード・`split_once(':')`・定数時間比較 | 標準/暗号クレートの仕様と spec 述語への橋渡し | 単体テスト（大文字小文字 `Basic`・不正 Base64・パスワード内 `:`・定数時間比較・境界値） |
| SQLx + PostgreSQL | DB 実行器・`FOR UPDATE` 直列化・制約・`REPEATABLE READ READ ONLY` スナップショット読込と `judgement IS NOT NULL` 抽出の正しさ | 実 DB テストで read/write 0 回・UPSERT・制約・CHAR-3 確認 |
| Utoipa 生成 | マクロ生成コード | OpenAPI 差分と生成クライアント差分確認 |
| Web (Next.js) Basic 認証・起動検証・Origin 検証 | Verus 非対象の TypeScript 層 | Vitest コンポーネントテスト・Playwright E2E・`503`/`401`/`403` 統合テスト |

## テスト方針(実装時に実行)

- API 認証失敗時: DB アクセス 0 回（読取・書込両方）、`401` + `WWW-Authenticate` + RFC 9457、`415`/`400` より優先。
- 起動時検証: `ADMIN_BASIC_USER`（未設定・空・`:` 含む）、`ADMIN_BASIC_PASSWORD`（未設定・空・Unicode 19 文字 vs 20 文字、サロゲートペア含む）を API・Web 両方で検証。
- API 状態遷移とエラー形式: 承認・却下・候補外追加・確認完了・バケット上書き/解除の `200/201/204/400/404/409/415`（全エラー RFC 9457、`422` 非返却）、完了済み非上書き、同時実行整合。
- 評価データ: `completed` のみ抽出、3 バケット＋`no_work`、手動上書き優先と解除、複数ページカーソルページング重複/欠落なし、FNV-1a 64bit 決定性、`summary` と `records` の一致。
- キャラクター検索: 複数作品所属キャラの重複なしページング、`query` の `LIKE` エスケープ・空白処理。
- 強調レンジ: UTF-16 コード単位で日本語・絵文字/サロゲートペア・複数出現・ASCII 大文字小文字・空語/`detail_text=null` のズレがないこと。
- Web / E2E: `/admin` 認証・`503` フェイルクローズ、`/admin/products/:id` への直接アクセス（ディープリンク）後の `/admin/api/**` 呼出、一覧・ステータス絞り込み、詳細・強調表示、候補操作・エラー表示、バケット分布・手動修正、`/admin/api/**` の `Origin` 検証 `403`。
- 既存候補生成回帰: `crates/app/tests/candidates.rs` の CHAR-3 系（人手追加 `added_manually = true` 行の保持を含む）。

## 主要判断

- **決定:** Basic 認証以外は導入しない（M5 で置換）。`ADMIN_BASIC_USER` は未設定・空・`:` 含むで起動失敗、`ADMIN_BASIC_PASSWORD` は未設定・空・Unicode 20 文字未満で起動失敗（API 起動・Web `instrumentation.ts` 起動の両方、Web ミドルウェアも `503` フェイルクローズ）。
- **決定:** 確認完了状態は `product_reviews` で管理し、未登録（新規クロール商品含む）は `pending` 扱い、未完了商品では誤クリック修正のため通常候補の `approved <-> rejected` 切替 (`204`) と手動追加行の `DELETE` (`204`) を許可する。未判定候補（キャラ/団体）残存時の完了は `409`、既に完了済みの `POST /complete` は非上書き `204`、完了済み商品への候補操作・追加・削除はすべて `409`。
- **決定:** 候補外追加は `product_characters` に `added_manually = true`（`CHECK (NOT added_manually OR (judgement IS NOT NULL AND judgement = 'approved'))`）、`term = characters.name`, `kind = 'full_name'`, `field = 'detail'`, `judgement = 'approved'`, `judged_at = now()` で保存する。
- **決定:** `completed_by` と `evaluation_buckets.updated_by` は Basic 認証の `ADMIN_BASIC_USER` を保存する。
- **決定:** 作品バケットは `popular` / `few_shot` / `exclude_from_training` の 3 種すべてを評価データに含めて解決済みバケット名付きで返し、`work_id IS NULL` は `bucket=null`（フィルタ・サマリーは `no_work`）とする。
- **決定:** 作品バケット決定は案A（FNV-1a 64bit ＋ 総商品数しきい値 20 の決定的自動分類、`evaluation_buckets` の手動上書き優先）とし、`summary` と `records` で `resolve_work_bucket` を共用する。
- **決定:** 強調レンジは UTF-16 コード単位の半開区間 `[start, end)`、本文選択は `candidate_source` と同一規則とする。
- **決定:** API の `/api/v1/admin` は `require_admin_basic_auth` (`401`) → `require_json_content_type` (`415`) のミドルウェア順とカスタム/明示パース (`400` RFC 9457) を採用する。Web の動的 GET・変更系はすべて `/admin/api/{path}` → `${API_INTERNAL_URL}/api/v1/admin/{path}` を経由し、変更系は `ADMIN_ALLOWED_ORIGIN` との `Origin` 厳密一致を検証する（欠落・不一致 `403`）。
- **決定:** マイグレーション `migrations/20270101000000_admin_reviews.sql` で `product_reviews`・`evaluation_buckets`・`product_characters.added_manually` と制約を追加し、既存商品の初期値を `pending` で埋める。
- **決定:** `REVIEW-1` は M3-4 ローカル不変条件とし、グローバル ID は `BASIC-1` と `CHAR-3` を維持する。
