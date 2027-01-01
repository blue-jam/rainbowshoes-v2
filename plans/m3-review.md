Status: ready to prove

# M3-4: 確認画面と評価データ

| Author(s) | Tags |
| --------- | ---- |
| blue_jam  | `admin`, `basic-auth`, `candidates`, `evaluation`, `verus` |

[索引](__plan__.md) · [M3 の全体](m3-judgement.md) · [Research](../research/m3-review.md) · [候補生成](m3-candidates.md)

# Summary

- **What it does:** `/admin` と `/api/v1/admin` に確認画面と管理 API を追加し、候補の承認/却下/候補外追加/確認完了と、確認完了商品のみを使う評価データ抽出を提供する。
- **Entrypoints:**
  - `管理API Basic認証入口` → `require_admin_basic_auth`: `/api/v1/admin` への全リクエストを入口で検証し、Basic 資格情報が一致しない要求は確認用ハンドラーへ転送せず 401 を返し、一致する要求だけ転送する.

## Decisions

- **決定:** 認証は M5 まで Basic のみで、`ADMIN_BASIC_USER` と `ADMIN_BASIC_PASSWORD` を使う。`ADMIN_BASIC_USER` は未設定・空文字・`:` を含む場合（RFC 7617）に起動失敗、`ADMIN_BASIC_PASSWORD` は未設定・空文字・Unicode スカラー値数 20 文字未満（Rust は `chars().count()`、TypeScript は `[...password].length`）で起動失敗とする。API は `ApiConfig::from_env`、Web は Next.js `instrumentation.ts` の起動時検証で起動を停止し、さらに Web ミドルウェアでも不正設定時は `503 Service Unavailable`（`401` にはしない）でフェイルクローズする。
- **決定:** `Authorization` ヘッダーの `Basic` スキーム判定は API・Web ともに RFC 9110/7617 準拠の ASCII 大文字小文字無視とし、Base64 復号後に先頭 `:` のみで分割（`split_once(':')`、パスワード中の `:` を許容）して定数時間比較を行う。認証失敗時は `401 Unauthorized`、`WWW-Authenticate: Basic realm="admin"`、RFC 9457 Problem Details ボディを返し、資格情報本体を含まない失敗ログを出力する。API・Web (`/admin/api/**` およびミドルウェア) の全エラー応答は RFC 9457 (`application/problem+json`) とする。
- **決定:** 新規クロール商品を含め、`product_reviews` に行が存在しない商品は `status = 'pending'` として扱う（一覧・詳細は `LEFT JOIN` + `COALESCE(status, 'pending')`、`POST /complete` は UPSERT）。
- **決定:** 候補外追加は `product_characters` に `kind='full_name'`, `field='detail'`, `term=characters.name`, `judgement='approved'`, `judged_at=now()`, `added_manually=true` で保存し、DB 制約 `CHECK (NOT added_manually OR (judgement IS NOT NULL AND judgement = 'approved'))` で整合を強制する。M3-6 の再現率計測では確認完了商品の `approved` 集合を正解とし、`added_manually` は UI 表示と取りこぼし分析に使う。
- **決定:** `completed_by` および `evaluation_buckets.updated_by` は Basic 認証で通過した `ADMIN_BASIC_USER` を保存する。
- **決定:** 本文 (`detail_text`) の選択規則は `candidate_source` と同一（`offers.detail_text IS NOT NULL ORDER BY created_at, id LIMIT 1`、不在時は `null`）とする。一致語強調は `field` (`"product_name"`|`detail`), `start`, `end`, `term` の配列で返し、`start`/`end` は UTF-16 コード単位の半開区間 `[start, end)` とする。
- **決定:** 候補操作の `{subject}` は `product_characters.character_id` または `product_groups.group_id`（どちらも UUIDv7）とし、キャラクター候補 (`subject_type="character"`)・団体候補 (`subject_type="group"`) のどちらでも受け付ける。承認/却下は body なし（空ボディまたは `{}`）、候補外追加は `{"character_id":"<UUID>"}` を受ける。
- **決定:** 商品単位の変更系操作（`approve`, `reject`, `POST /characters`, `DELETE /characters/{character_id}`, `POST /complete`）はトランザクション冒頭で `SELECT id FROM products WHERE id = $1 FOR UPDATE` により直列化する。承認/却下は成功時 `204`、候補外追加は成功時 `201`（作成行 JSON 返却）、手動追加取り消しは成功時 `204`。未完了 (`pending`) 商品の通常候補（`added_manually = false` のキャラクター候補および団体候補）は、誤クリック修正のため `approved <-> rejected` の切り替えと同一値の再実行をいずれも `204` で許可する（変更時は `judged_at = now()`, `updated_at = now()` を更新）。手動追加行 (`added_manually = true`) は DB 制約上 `rejected` に変更せず（`/reject` は `409`）、誤追加の取り消しは未完了中に `DELETE /api/v1/admin/products/{product_id}/characters/{character_id}`（`204`）で行う。存在しない商品・候補・キャラクターは `404`、既に登録済みのキャラクター追加は `409`、通常候補に対する `DELETE` は `409`、確認完了済み (`completed`) 商品への判定変更・候補追加・削除はすべて `409` とする。
- **決定:** 確認完了 (`POST /complete`) は、既に `product_reviews.status = 'completed'` なら `completed_at` / `completed_by` を上書きせず即座に冪等 `204` を返す。未完了時は `product_characters` と `product_groups` のいずれかに `judgement IS NULL` 行があれば `409`、なければ `completed` を UPSERT して `204` を返す。完了後にワーカー再生成で未判定候補が追加されても、評価データ抽出は `judgement IS NOT NULL` の行だけを使うため評価正解は変わらない。
- **決定:** 評価データの作品バケットは `popular` / `few_shot` / `exclude_from_training` の 3 種とし、3 種すべてを評価データに含めて解決済み `bucket` と `bucket_source` (`auto`|`manual`) を付けて返す。作品未付与 (`products.work_id IS NULL`) の確認完了商品も評価データに含め、`bucket=null`, `bucket_source=null` とする（クエリフィルタとサマリーキーの呼称は `no_work` に統一）。`GET /evaluation/summary` と `GET /evaluation/records` は同一の検証済みバケット解決関数 `resolve_work_bucket` を共用する。
- **決定:** 作品バケットの決定は **案A（決定的な自動ルール＋手動上書き優先）** を採用する。`evaluation_buckets` に手動上書きがある作品は常に手動指定を優先し、未登録の作品は `work_id` の 16 バイト（RFC 9562 ビッグエンディアン）に対する FNV-1a 64bit（`offset_basis=0xcbf29ce484222325`, `prime=0x100000001b3`）`% 100 < 20` なら `exclude_from_training`、それ以外は作品の総商品数（未収録時は 0 扱い）`>= 20` なら `popular`、未満なら `few_shot` と自動決定する。
- **決定:** 一覧 API は `status` (`pending`|`completed`, 任意)・`cursor`・`limit(1..100, 既定50)`、キャラクター検索 API は `query`・`work_id`・`cursor`・`limit(1..100, 既定20)`（多対多の `works` 配列を返し `character_id` 重複なし）、評価データ API は `cursor`・`limit(1..500, 既定100)`・`bucket` (`popular`|`few_shot`|`exclude_from_training`|`no_work`, 任意) を受け、商品系は `product_id ASC`、キャラクター検索は `character_id ASC` で `limit + 1` 先読みにより `{ "items": [...], "next_cursor": "<UUID>" | null }` を返す（後続がなければ `next_cursor = null`）。
- **決定:** クロスサイト書き込み防止と厳密なエラー順序のため、API の `/api/v1/admin` サブルーターは外側から `require_admin_basic_auth` (`401`) → `require_json_content_type`（`POST`/`PUT` で RFC 9110 に従いメディアタイプ部 `type/subtype` を ASCII 大文字小文字無視で `application/json` と照合し `; charset=utf-8` 等のパラメータを許容、欠落・不正形式・他メディアタイプは `415`）の順にミドルウェアを装着し、さらに各ハンドラーは Axum 標準の `Query`/`Path`/`Json` の `text/plain`・`422` を返さないようカスタム extractor または `RawQuery`/`Bytes` 明示パースで入力不正（未知・重複クエリ、`GET /characters` の `query` 以外の空文字パラメータ、全 JSON ボディの余剰フィールド `deny_unknown_fields` を含む）をすべて `400` (`application/problem+json`) へ変換する。`DELETE` は非単純 CORS メソッドのため `415` 対象外とする。Web (`/admin`) からの動的 GET および変更系操作はすべて `/admin/api/{path}` → `${API_INTERNAL_URL}/api/v1/admin/{path}`（クエリ維持、`.`/`..` 等のパストラバーサルは `400` 拒否、`API_INTERNAL_URL` 既定値は compose で `http://api:8080`、ローカルで `http://127.0.0.1:8080`）の 1:1 プロキシを経由し、変更系 (`POST`/`PUT`/`DELETE`) では `Origin` 必須かつ `ADMIN_ALLOWED_ORIGIN`（本番 `compose.yaml` で `https://rainbowshoes.moe`、ローカル未設定時のみ `request.nextUrl.origin`）と厳密一致しない場合 `403` とする。エラー評価順は `503(web設定不正) -> 401 -> 403(web) -> 415 -> 400 -> 404 -> 409`（内部障害・DB 失敗時は `500`）とし、全エラーを RFC 9457 (`application/problem+json`) で返す。
- **決定:** `REVIEW-1` は M3-4 のローカル不変条件とし、`docs/PLAN.md` 4 章のグローバル仕様 ID は既存の `BASIC-1` と `CHAR-3` を維持する。また利用者の「実装前に計画文書のレビューと承認を取る」指示に従い、`docs/verification.md` 手順 5〜10（実コード空スケルトン・`pdd_spot`・`pdd_refute`・仕様変異テスト・`spec-quality`）は意図的に計画承認後・実装フェーズ冒頭へ配置する（承認後に実ファイルへのリンクへ更新し `Status: ready to prove` へ遷移する）。

# Entrypoints

## 1. `管理API Basic認証入口` → `require_admin_basic_auth`

- **Description:** `/api/v1/admin` への全リクエストを入口で検証し、Basic 資格情報が一致しない要求は確認用ハンドラーへ転送せず 401 を返し、一致する要求だけ転送する.

### Formal Spec

<details>
<summary>Formal spec</summary>

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L178-L192)

```rust
pub async fn require_admin_basic_auth(
    auth: State<AdminBasicAuth>,
    req: Request,
    next: Next,
) -> (response: Response)
    ensures
        // BASIC-1: 資格情報が一致しない要求は確認用データを読み書きせず401を返す。
        unauthorized_request_returns_401_without_forwarding(req, auth.0, response),
        // BASIC-1-FWD: 資格情報が一致する要求は確認用ハンドラーへ転送する。
        authorized_request_is_forwarded(req, auth.0, response),
;
```

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L158-L174)

```rust
// TRUSTED: invokes axum::middleware::Next::run(req) once and returns its Response unmodified.
#[verifier::external_body]
async fn forward_authenticated_admin_request(
    next: Next,
    req: Request,
    auth: &AdminBasicAuth,
) -> (response: Response)
    requires
        // Note: Basic 資格情報が一致した要求だけを後続ハンドラーへ転送できる。
        basic_credentials_match(req, *auth),
    ensures
        // Note: 応答は後続ハンドラーへ転送した結果である。
        response_was_forwarded(response),
;
```

[crates/domain/src/review.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/domain/src/review.rs#L366-L385)

```rust
pub fn resolve_work_bucket(
    work_id: Option<&WorkIdBytes>,
    manual_buckets: &Vec<ManualWorkBucket>,
    work_counts: &Vec<WorkProductCount>,
) -> (resolved: ResolvedWorkBucket)
    requires
        // Note: 手動バケット指定および作品別商品数は work_id ごとに一意である。
        manual_buckets_are_unique_by_work_id(manual_buckets@),
        work_counts_are_unique_by_work_id(work_counts@),
    ensures
        // Note: work_id が None なら null、手動指定があれば manual、なければ FNV-1a と商品数(未収録時 0)の決定的自動分類を返す。
        resolved_bucket_matches_manual_override_or_auto_rule(
            work_id,
            manual_buckets@,
            work_counts@,
            resolved,
        ),
;
```

[crates/domain/src/review.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/domain/src/review.rs#L390-L418)

```rust
pub fn select_evaluation_records_page(
    products: &Vec<EvaluationCandidateProduct>,
    manual_buckets: &Vec<ManualWorkBucket>,
    work_counts: &Vec<WorkProductCount>,
    query: &EvaluationRecordsQuerySpec,
) -> (page: EvaluationRecordsPage)
    requires
        // Note: 入力の product_id は昇順かつ重複がない。
        products_are_sorted_and_unique_by_id(products@),
        // Note: 手動バケット指定は work_id ごとに一意である。
        manual_buckets_are_unique_by_work_id(manual_buckets@),
        // Note: 作品別商品数は work_id ごとに一意である。
        work_counts_are_unique_by_work_id(work_counts@),
        // Note: limit は 1..=500 の範囲内である。
        evaluation_limit_is_in_range(query.limit),
    ensures
        // REVIEW-1: 確認完了商品の要求ページを解決済みバケット付きで重複なく返す。
        evaluation_page_contains_only_completed_matching_products_in_order(
            products@,
            manual_buckets@,
            work_counts@,
            *query,
            page,
        ),
;
```

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L195-L205)

```rust
pub async fn get_evaluation_records(
    state: State<AdminAppState>,
    query: RawQuery,
) -> (response: Response)
    ensures
        // Note: REVIEW-1 — クエリ不正は 400、DB 失敗は 500、成功時は state.0 のスナップショットに対する REVIEW-1 適合 200 応答のみ返す。
        evaluation_handler_returns_400_500_or_verified_200_page(state.0, query.0, response),
;
```

[Existing CHAR-3 DB preservation layer: crates/app/src/candidate_store.rs (domain planner: crates/domain/src/candidate.rs)](https://github.com/blue-jam/rainbowshoes-v2/blob/e0b0128ec110624a5ac11072acb5c2bb37bda49f/crates/app/src/candidate_store.rs#L276-L316)

```rust
pub fn plan_candidate_changes(
    stored: &Vec<StoredCandidate>,
    found: &Vec<Candidate>,
) -> (changes: Vec<CandidateChange>)
    requires
        // Note: 既存行と新規候補に重複がない。
        no_stored_pair_is_listed_twice(stored@),
        no_pair_is_listed_twice(found@),
    ensures
        // CHAR-3: 人が確定または却下した結果は自動判定で上書きしない。
        judged_rows_are_left_alone(stored@, changes@),
;
```

</details>

### Formal Model

<details>
<summary>Formal model</summary>

[Planned TLA+ state model (baseline router: crates/app/src/http.rs)](https://github.com/blue-jam/rainbowshoes-v2/blob/e0b0128ec110624a5ac11072acb5c2bb37bda49f/crates/app/src/http.rs#L13-L21)

```tla
---- MODULE AdminReviewSystem ----
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Products,        \* 有限の自然数集合 1..N（product_id 昇順を表現）
  Works,           \* 有限の自然数集合 1..M
  Candidates,      \* 有限の候補集合
  Buckets,         \* {"popular", "few_shot", "exclude_from_training"}
  ProductWork,     \* [Products -> Works \cup {NULL}]
  WorkCount,       \* [Works -> 0..50]
  WorkHash,        \* [Works -> 0..99]（小規模検査で < 20 と >= 20 の両方を割り当てる）
  NULL

VARIABLES
  last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
  review_status, cand_judgement, manual_added, manual_bucket,
  eval_page, eval_next_cursor, query_filter, query_cursor, query_limit,
  last_action, prev_cand_judgement

AutoBucket(w, cnt) ==
  IF WorkHash[w] < 20 THEN "exclude_from_training"
  ELSE IF cnt >= 20 THEN "popular"
  ELSE "few_shot"

ResolvedBucket(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN manual_bucket[w]
  ELSE AutoBucket(w, WorkCount[w])

ResolvedSource(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN "manual"
  ELSE "auto"

MatchesFilter(b, f) ==
  \/ f = "any"
  \/ (f = "no_work" /\ b = NULL)
  \/ (f \in Buckets /\ b = f)

HasUnjudged(p) ==
  \E c \in Candidates: cand_judgement[p][c] = "unjudged"

EligibleIds(f, cur) ==
  { p \in Products :
      /\ review_status[p] = "completed"
      /\ p > cur
      /\ MatchesFilter(ResolvedBucket(ProductWork[p]), f) }

RECURSIVE SortedSeq(_)
SortedSeq(S) ==
  IF S = {} THEN << >>
  ELSE LET m == CHOOSE x \in S : \A y \in S : x <= y
       IN << m >> \o SortedSeq(S \ {m})

Prefix(seq, lim) ==
  IF Len(seq) <= lim THEN seq ELSE SubSeq(seq, 1, lim)

BuildPage(f, cur, lim) ==
  LET ids == Prefix(SortedSeq(EligibleIds(f, cur)), lim)
  IN [ i \in 1..Len(ids) |->
       [ product_id |-> ids[i],
         work_id |-> ProductWork[ids[i]],
         bucket |-> ResolvedBucket(ProductWork[ids[i]]),
         bucket_source |-> ResolvedSource(ProductWork[ids[i]]),
         approved |-> { c \in Candidates : cand_judgement[ids[i]][c] = "approved" },
         rejected |-> { c \in Candidates : cand_judgement[ids[i]][c] = "rejected" } ] ]

ExpectedNextCursor(f, cur, lim) ==
  LET all_ids == SortedSeq(EligibleIds(f, cur))
  IN IF Len(all_ids) > lim THEN all_ids[lim] ELSE NULL

Init ==
  /\ last_auth_ok = TRUE
  /\ last_status = 0
  /\ last_forwarded = FALSE
  /\ last_db_read = FALSE
  /\ last_db_write = FALSE
  /\ review_status = [p \in Products |-> "pending"]
  /\ cand_judgement \in [Products -> [Candidates -> {"none", "unjudged"}]]
  /\ manual_added = [p \in Products |-> [c \in Candidates |-> FALSE]]
  /\ manual_bucket = [w \in Works |-> NULL]
  /\ eval_page = << >>
  /\ eval_next_cursor = NULL
  /\ query_filter = "any"
  /\ query_cursor = 0
  /\ query_limit = 2
  /\ last_action = "init"
  /\ prev_cand_judgement = cand_judgement

HandleUnauthorized ==
  /\ last_auth_ok' = FALSE
  /\ last_status' = 401
  /\ last_forwarded' = FALSE
  /\ last_db_read' = FALSE
  /\ last_db_write' = FALSE
  /\ last_action' = "unauthorized"
  /\ prev_cand_judgement' = cand_judgement
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket, eval_page,
                 eval_next_cursor, query_filter, query_cursor, query_limit>>

HandleJudge(p, c, j) ==
  /\ p \in Products /\ c \in Candidates /\ j \in {"approved", "rejected"}
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "judge"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF review_status[p] = "completed" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF manual_added[p][c] = TRUE /\ j = "rejected" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF cand_judgement[p][c] = j THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = j]
  /\ UNCHANGED <<review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleAddManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "add_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" \/ cand_judgement[p][c] /= "none" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 201
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "approved"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = TRUE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "delete_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE IF review_status[p] = "completed" \/ manual_added[p][c] = FALSE THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "none"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = FALSE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleComplete(p) ==
  /\ p \in Products
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "complete"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE IF HasUnjudged(p) THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ review_status' = [review_status EXCEPT ![p] = "completed"]
  /\ UNCHANGED <<cand_judgement, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleSetBucket(w, b) ==
  /\ w \in Works /\ b \in Buckets
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "set_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = b]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteBucket(w) ==
  /\ w \in Works
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "delete_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = NULL]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleGetEvaluationRecords(f, cur, lim) ==
  /\ f \in (Buckets \cup {"any", "no_work"})
  /\ cur \in (Products \cup {0})
  /\ lim \in 1..Cardinality(Products)
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = FALSE
  /\ last_status' = 200
  /\ last_action' = "get_eval"
  /\ prev_cand_judgement' = cand_judgement
  /\ query_filter' = f
  /\ query_cursor' = cur
  /\ query_limit' = lim
  /\ eval_page' = BuildPage(f, cur, lim)
  /\ eval_next_cursor' = ExpectedNextCursor(f, cur, lim)
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket>>

HandleRegenerate(p, c, next_val) ==
  /\ p \in Products /\ c \in Candidates /\ next_val \in {"none", "unjudged"}
  /\ cand_judgement[p][c] \in {"none", "unjudged"}
  /\ last_action' = "regenerate"
  /\ prev_cand_judgement' = cand_judgement
  /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = next_val]
  /\ UNCHANGED <<last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
                 review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

Next ==
  \/ HandleUnauthorized
  \/ \E p \in Products, c \in Candidates, j \in {"approved", "rejected"}: HandleJudge(p, c, j)
  \/ \E p \in Products, c \in Candidates: HandleAddManualCharacter(p, c)
  \/ \E p \in Products, c \in Candidates: HandleDeleteManualCharacter(p, c)
  \/ \E p \in Products: HandleComplete(p)
  \/ \E w \in Works, b \in Buckets: HandleSetBucket(w, b)
  \/ \E w \in Works: HandleDeleteBucket(w)
  \/ \E f \in (Buckets \cup {"any", "no_work"}), cur \in (Products \cup {0}), lim \in 1..Cardinality(Products):
       HandleGetEvaluationRecords(f, cur, lim)
  \/ \E p \in Products, c \in Candidates, next_val \in {"none", "unjudged"}:
       HandleRegenerate(p, c, next_val)

(* BASIC-1: 資格情報が一致しない要求は確認用データを読み書きせず401を返す。 *)
BASIC1 ==
  (last_status /= 0 /\ last_auth_ok = FALSE) =>
    /\ last_status = 401
    /\ last_forwarded = FALSE
    /\ last_db_read = FALSE
    /\ last_db_write = FALSE

(* BASIC-1-FWD: 資格情報が一致する要求は確認用ハンドラーへ転送する。 *)
BASIC1_FWD ==
  (last_status /= 0 /\ last_auth_ok = TRUE) => last_forwarded = TRUE

(* REVIEW-1: 確認完了商品の要求ページを解決済みバケット付きで重複なく返す。 *)
REVIEW1 ==
  last_status = 200 =>
    /\ eval_page = BuildPage(query_filter, query_cursor, query_limit)
    /\ eval_next_cursor = ExpectedNextCursor(query_filter, query_cursor, query_limit)
    /\ Len(eval_page) <= query_limit
    /\ \A i \in 1..Len(eval_page):
         /\ review_status[eval_page[i].product_id] = "completed"
         /\ eval_page[i].bucket = ResolvedBucket(eval_page[i].work_id)
         /\ eval_page[i].bucket_source = ResolvedSource(eval_page[i].work_id)
         /\ MatchesFilter(eval_page[i].bucket, query_filter)
         /\ eval_page[i].product_id > query_cursor
         /\ eval_page[i].approved = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "approved" }
         /\ eval_page[i].rejected = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "rejected" }
    /\ \A i, j \in 1..Len(eval_page):
         i < j => eval_page[i].product_id < eval_page[j].product_id

(* CHAR-3: 人が確定または却下した結果は自動判定で上書きしない。 *)
CHAR3 ==
  last_action = "regenerate" =>
    \A p \in Products, c \in Candidates:
      prev_cand_judgement[p][c] \in {"approved", "rejected"} =>
        cand_judgement[p][c] = prev_cand_judgement[p][c]
====
```

</details>

### Invariants

<details>
<summary>BASIC-1: 資格情報が一致しない要求は確認用データを読み書きせず401を返す。</summary>

```mermaid
flowchart LR
  req["/api/v1/admin/*"] --> auth{"Basic 一致?"}
  auth -->|No| deny["401 + WWW-Authenticate"]
  deny --> stop["next 未呼出 / DB 読み書き 0 回"]
  auth -->|Yes| pass["確認用ハンドラーへ転送"]
```

**Caption:** 認証ミドルウェアは `Db` を保持せず、資格情報が一致しない要求では `next` を呼ばず 401 を返して終了する。

**Formal spec**

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L178-L192)

```rust
pub async fn require_admin_basic_auth(
    auth: State<AdminBasicAuth>,
    req: Request,
    next: Next,
) -> (response: Response)
    ensures
        // BASIC-1: 資格情報が一致しない要求は確認用データを読み書きせず401を返す。
        unauthorized_request_returns_401_without_forwarding(req, auth.0, response),
        authorized_request_is_forwarded(req, auth.0, response),
;
```

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L158-L174)

```rust
// TRUSTED: invokes axum::middleware::Next::run(req) once and returns its Response unmodified.
#[verifier::external_body]
async fn forward_authenticated_admin_request(
    next: Next,
    req: Request,
    auth: &AdminBasicAuth,
) -> (response: Response)
    requires
        // Note: Basic 資格情報が一致した要求だけを後続ハンドラーへ転送できる。
        basic_credentials_match(req, *auth),
    ensures
        // Note: 応答は後続ハンドラーへ転送した結果である。
        response_was_forwarded(response),
;
```

**Formal model**

[Planned TLA+ state model (baseline router: crates/app/src/http.rs)](https://github.com/blue-jam/rainbowshoes-v2/blob/e0b0128ec110624a5ac11072acb5c2bb37bda49f/crates/app/src/http.rs#L13-L21)

```tla
---- MODULE AdminReviewSystem ----
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Products,        \* 有限の自然数集合 1..N（product_id 昇順を表現）
  Works,           \* 有限の自然数集合 1..M
  Candidates,      \* 有限の候補集合
  Buckets,         \* {"popular", "few_shot", "exclude_from_training"}
  ProductWork,     \* [Products -> Works \cup {NULL}]
  WorkCount,       \* [Works -> 0..50]
  WorkHash,        \* [Works -> 0..99]（小規模検査で < 20 と >= 20 の両方を割り当てる）
  NULL

VARIABLES
  last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
  review_status, cand_judgement, manual_added, manual_bucket,
  eval_page, eval_next_cursor, query_filter, query_cursor, query_limit,
  last_action, prev_cand_judgement

AutoBucket(w, cnt) ==
  IF WorkHash[w] < 20 THEN "exclude_from_training"
  ELSE IF cnt >= 20 THEN "popular"
  ELSE "few_shot"

ResolvedBucket(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN manual_bucket[w]
  ELSE AutoBucket(w, WorkCount[w])

ResolvedSource(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN "manual"
  ELSE "auto"

MatchesFilter(b, f) ==
  \/ f = "any"
  \/ (f = "no_work" /\ b = NULL)
  \/ (f \in Buckets /\ b = f)

HasUnjudged(p) ==
  \E c \in Candidates: cand_judgement[p][c] = "unjudged"

EligibleIds(f, cur) ==
  { p \in Products :
      /\ review_status[p] = "completed"
      /\ p > cur
      /\ MatchesFilter(ResolvedBucket(ProductWork[p]), f) }

RECURSIVE SortedSeq(_)
SortedSeq(S) ==
  IF S = {} THEN << >>
  ELSE LET m == CHOOSE x \in S : \A y \in S : x <= y
       IN << m >> \o SortedSeq(S \ {m})

Prefix(seq, lim) ==
  IF Len(seq) <= lim THEN seq ELSE SubSeq(seq, 1, lim)

BuildPage(f, cur, lim) ==
  LET ids == Prefix(SortedSeq(EligibleIds(f, cur)), lim)
  IN [ i \in 1..Len(ids) |->
       [ product_id |-> ids[i],
         work_id |-> ProductWork[ids[i]],
         bucket |-> ResolvedBucket(ProductWork[ids[i]]),
         bucket_source |-> ResolvedSource(ProductWork[ids[i]]),
         approved |-> { c \in Candidates : cand_judgement[ids[i]][c] = "approved" },
         rejected |-> { c \in Candidates : cand_judgement[ids[i]][c] = "rejected" } ] ]

ExpectedNextCursor(f, cur, lim) ==
  LET all_ids == SortedSeq(EligibleIds(f, cur))
  IN IF Len(all_ids) > lim THEN all_ids[lim] ELSE NULL

Init ==
  /\ last_auth_ok = TRUE
  /\ last_status = 0
  /\ last_forwarded = FALSE
  /\ last_db_read = FALSE
  /\ last_db_write = FALSE
  /\ review_status = [p \in Products |-> "pending"]
  /\ cand_judgement \in [Products -> [Candidates -> {"none", "unjudged"}]]
  /\ manual_added = [p \in Products |-> [c \in Candidates |-> FALSE]]
  /\ manual_bucket = [w \in Works |-> NULL]
  /\ eval_page = << >>
  /\ eval_next_cursor = NULL
  /\ query_filter = "any"
  /\ query_cursor = 0
  /\ query_limit = 2
  /\ last_action = "init"
  /\ prev_cand_judgement = cand_judgement

HandleUnauthorized ==
  /\ last_auth_ok' = FALSE
  /\ last_status' = 401
  /\ last_forwarded' = FALSE
  /\ last_db_read' = FALSE
  /\ last_db_write' = FALSE
  /\ last_action' = "unauthorized"
  /\ prev_cand_judgement' = cand_judgement
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket, eval_page,
                 eval_next_cursor, query_filter, query_cursor, query_limit>>

HandleJudge(p, c, j) ==
  /\ p \in Products /\ c \in Candidates /\ j \in {"approved", "rejected"}
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "judge"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF review_status[p] = "completed" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF manual_added[p][c] = TRUE /\ j = "rejected" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF cand_judgement[p][c] = j THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = j]
  /\ UNCHANGED <<review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleAddManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "add_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" \/ cand_judgement[p][c] /= "none" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 201
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "approved"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = TRUE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "delete_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE IF review_status[p] = "completed" \/ manual_added[p][c] = FALSE THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "none"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = FALSE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleComplete(p) ==
  /\ p \in Products
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "complete"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE IF HasUnjudged(p) THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ review_status' = [review_status EXCEPT ![p] = "completed"]
  /\ UNCHANGED <<cand_judgement, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleSetBucket(w, b) ==
  /\ w \in Works /\ b \in Buckets
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "set_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = b]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteBucket(w) ==
  /\ w \in Works
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "delete_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = NULL]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleGetEvaluationRecords(f, cur, lim) ==
  /\ f \in (Buckets \cup {"any", "no_work"})
  /\ cur \in (Products \cup {0})
  /\ lim \in 1..Cardinality(Products)
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = FALSE
  /\ last_status' = 200
  /\ last_action' = "get_eval"
  /\ prev_cand_judgement' = cand_judgement
  /\ query_filter' = f
  /\ query_cursor' = cur
  /\ query_limit' = lim
  /\ eval_page' = BuildPage(f, cur, lim)
  /\ eval_next_cursor' = ExpectedNextCursor(f, cur, lim)
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket>>

HandleRegenerate(p, c, next_val) ==
  /\ p \in Products /\ c \in Candidates /\ next_val \in {"none", "unjudged"}
  /\ cand_judgement[p][c] \in {"none", "unjudged"}
  /\ last_action' = "regenerate"
  /\ prev_cand_judgement' = cand_judgement
  /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = next_val]
  /\ UNCHANGED <<last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
                 review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

Next ==
  \/ HandleUnauthorized
  \/ \E p \in Products, c \in Candidates, j \in {"approved", "rejected"}: HandleJudge(p, c, j)
  \/ \E p \in Products, c \in Candidates: HandleAddManualCharacter(p, c)
  \/ \E p \in Products, c \in Candidates: HandleDeleteManualCharacter(p, c)
  \/ \E p \in Products: HandleComplete(p)
  \/ \E w \in Works, b \in Buckets: HandleSetBucket(w, b)
  \/ \E w \in Works: HandleDeleteBucket(w)
  \/ \E f \in (Buckets \cup {"any", "no_work"}), cur \in (Products \cup {0}), lim \in 1..Cardinality(Products):
       HandleGetEvaluationRecords(f, cur, lim)
  \/ \E p \in Products, c \in Candidates, next_val \in {"none", "unjudged"}:
       HandleRegenerate(p, c, next_val)

(* BASIC-1: 資格情報が一致しない要求は確認用データを読み書きせず401を返す。 *)
BASIC1 ==
  (last_status /= 0 /\ last_auth_ok = FALSE) =>
    /\ last_status = 401
    /\ last_forwarded = FALSE
    /\ last_db_read = FALSE
    /\ last_db_write = FALSE

BASIC1_FWD ==
  (last_status /= 0 /\ last_auth_ok = TRUE) => last_forwarded = TRUE

REVIEW1 ==
  last_status = 200 =>
    /\ eval_page = BuildPage(query_filter, query_cursor, query_limit)
    /\ eval_next_cursor = ExpectedNextCursor(query_filter, query_cursor, query_limit)
    /\ Len(eval_page) <= query_limit
    /\ \A i \in 1..Len(eval_page):
         /\ review_status[eval_page[i].product_id] = "completed"
         /\ eval_page[i].bucket = ResolvedBucket(eval_page[i].work_id)
         /\ eval_page[i].bucket_source = ResolvedSource(eval_page[i].work_id)
         /\ MatchesFilter(eval_page[i].bucket, query_filter)
         /\ eval_page[i].product_id > query_cursor
         /\ eval_page[i].approved = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "approved" }
         /\ eval_page[i].rejected = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "rejected" }
    /\ \A i, j \in 1..Len(eval_page):
         i < j => eval_page[i].product_id < eval_page[j].product_id

CHAR3 ==
  last_action = "regenerate" =>
    \A p \in Products, c \in Candidates:
      prev_cand_judgement[p][c] \in {"approved", "rejected"} =>
        cand_judgement[p][c] = prev_cand_judgement[p][c]
====
```

**Tests**

<details>
<summary>Scenario: 認証失敗時の一覧取得</summary>

```gherkin
@test @planned @unauthorized_products_returns_401_without_db_access
Scenario: 認証失敗時の一覧取得
  Given 無効な Basic 認証ヘッダー
  When GET /api/v1/admin/products を呼ぶ
  Then レスポンスは 401 で WWW-Authenticate ヘッダーを含む
  And 確認用 DB クエリは 0 回
```

</details>

<details>
<summary>Scenario: 認証失敗時の書き込み操作は415やDBより先に401を返す</summary>

```gherkin
@test @planned @unauthorized_write_returns_401_before_content_type_and_db
Scenario: 認証失敗時の書き込み操作は415やDBより先に401を返す
  Given Basic 認証ヘッダーがなく Content-Type も text/plain
  When POST /api/v1/admin/products/{id}/complete を呼ぶ
  Then レスポンスは 401 で WWW-Authenticate ヘッダーを含む
  And 確認用 DB クエリは 0 回
```

</details>

<details>
<summary>Scenario: Basic認証環境変数の不正設定で起動しない</summary>

```gherkin
@test @planned @invalid_admin_basic_env_prevents_startup
Scenario: Basic認証環境変数の不正設定で起動しない
  Given ADMIN_BASIC_USER が未設定・空文字・コロン含む、または ADMIN_BASIC_PASSWORD が未設定・空・20文字未満
  When ApiConfig の起動検証および Web 起動検証を実行する
  Then 起動エラーを返す
```

</details>

<details>
<summary>Scenario: 不正Content-TypeとWeb Origin不一致の拒否</summary>

```gherkin
@test @planned @cross_site_write_guards_reject_invalid_content_type_and_origin
Scenario: 不正Content-TypeとWeb Origin不一致の拒否
  Given 有効な Basic 認証ヘッダー
  When Content-Type が text/plain で POST /api/v1/admin/products/{id}/complete を呼ぶ
  Then API レスポンスは 415 (application/problem+json)
  When Web の /admin/api 変更系エンドポイントを不一致または欠落した Origin で呼ぶ
  Then Web レスポンスは 403 (application/problem+json)
```

</details>

<details>
<summary>Scenario: 未認証要求は転送せず401を返す(spot)</summary>

```gherkin
@test @proved @spot_unauthorized_request_returns_401_without_forwarding
Scenario: 未認証要求は転送せず401を返す(spot)
  Given Basic 資格情報が一致しない要求
  When unauthorized_request_returns_401_without_forwarding を評価する
  Then 401 Basic チャレンジ付きかつ未転送の応答のみが契約を満たす
```

</details>

<details>
<summary>Scenario: 未認証要求が転送される誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_unauth_forwarded_rejected
Scenario: 未認証要求が転送される誤答を弾く(refute)
  Given Basic 資格情報が一致しない要求が転送された応答
  When unauthorized_request_returns_401_without_forwarding の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 未認証要求が401以外を返す誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_unauth_non_401_rejected
Scenario: 未認証要求が401以外を返す誤答を弾く(refute)
  Given Basic 資格情報が一致しない要求に対する 401 以外の応答
  When unauthorized_request_returns_401_without_forwarding の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

</details>

<details>
<summary>BASIC-1-FWD: 資格情報が一致する要求は確認用ハンドラーへ転送する。</summary>

```mermaid
flowchart LR
  req["/api/v1/admin/*"] --> auth{"Basic 一致?"}
  auth -->|Yes| fwd["next.run(req) へ転送"]
  fwd --> res["ハンドラー応答を返却"]
```

**Caption:** 認証成功時は 401 で遮断せず、後続の確認用ハンドラーへ確実に転送する。

**Formal spec**

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L178-L192)

```rust
pub async fn require_admin_basic_auth(
    auth: State<AdminBasicAuth>,
    req: Request,
    next: Next,
) -> (response: Response)
    ensures
        unauthorized_request_returns_401_without_forwarding(req, auth.0, response),
        // BASIC-1-FWD: 資格情報が一致する要求は確認用ハンドラーへ転送する。
        authorized_request_is_forwarded(req, auth.0, response),
;
```

**Formal model**

[Planned TLA+ state model (baseline router: crates/app/src/http.rs)](https://github.com/blue-jam/rainbowshoes-v2/blob/e0b0128ec110624a5ac11072acb5c2bb37bda49f/crates/app/src/http.rs#L13-L21)

```tla
---- MODULE AdminReviewSystem ----
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Products,        \* 有限の自然数集合 1..N（product_id 昇順を表現）
  Works,           \* 有限の自然数集合 1..M
  Candidates,      \* 有限の候補集合
  Buckets,         \* {"popular", "few_shot", "exclude_from_training"}
  ProductWork,     \* [Products -> Works \cup {NULL}]
  WorkCount,       \* [Works -> 0..50]
  WorkHash,        \* [Works -> 0..99]（小規模検査で < 20 と >= 20 の両方を割り当てる）
  NULL

VARIABLES
  last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
  review_status, cand_judgement, manual_added, manual_bucket,
  eval_page, eval_next_cursor, query_filter, query_cursor, query_limit,
  last_action, prev_cand_judgement

AutoBucket(w, cnt) ==
  IF WorkHash[w] < 20 THEN "exclude_from_training"
  ELSE IF cnt >= 20 THEN "popular"
  ELSE "few_shot"

ResolvedBucket(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN manual_bucket[w]
  ELSE AutoBucket(w, WorkCount[w])

ResolvedSource(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN "manual"
  ELSE "auto"

MatchesFilter(b, f) ==
  \/ f = "any"
  \/ (f = "no_work" /\ b = NULL)
  \/ (f \in Buckets /\ b = f)

HasUnjudged(p) ==
  \E c \in Candidates: cand_judgement[p][c] = "unjudged"

EligibleIds(f, cur) ==
  { p \in Products :
      /\ review_status[p] = "completed"
      /\ p > cur
      /\ MatchesFilter(ResolvedBucket(ProductWork[p]), f) }

RECURSIVE SortedSeq(_)
SortedSeq(S) ==
  IF S = {} THEN << >>
  ELSE LET m == CHOOSE x \in S : \A y \in S : x <= y
       IN << m >> \o SortedSeq(S \ {m})

Prefix(seq, lim) ==
  IF Len(seq) <= lim THEN seq ELSE SubSeq(seq, 1, lim)

BuildPage(f, cur, lim) ==
  LET ids == Prefix(SortedSeq(EligibleIds(f, cur)), lim)
  IN [ i \in 1..Len(ids) |->
       [ product_id |-> ids[i],
         work_id |-> ProductWork[ids[i]],
         bucket |-> ResolvedBucket(ProductWork[ids[i]]),
         bucket_source |-> ResolvedSource(ProductWork[ids[i]]),
         approved |-> { c \in Candidates : cand_judgement[ids[i]][c] = "approved" },
         rejected |-> { c \in Candidates : cand_judgement[ids[i]][c] = "rejected" } ] ]

ExpectedNextCursor(f, cur, lim) ==
  LET all_ids == SortedSeq(EligibleIds(f, cur))
  IN IF Len(all_ids) > lim THEN all_ids[lim] ELSE NULL

Init ==
  /\ last_auth_ok = TRUE
  /\ last_status = 0
  /\ last_forwarded = FALSE
  /\ last_db_read = FALSE
  /\ last_db_write = FALSE
  /\ review_status = [p \in Products |-> "pending"]
  /\ cand_judgement \in [Products -> [Candidates -> {"none", "unjudged"}]]
  /\ manual_added = [p \in Products |-> [c \in Candidates |-> FALSE]]
  /\ manual_bucket = [w \in Works |-> NULL]
  /\ eval_page = << >>
  /\ eval_next_cursor = NULL
  /\ query_filter = "any"
  /\ query_cursor = 0
  /\ query_limit = 2
  /\ last_action = "init"
  /\ prev_cand_judgement = cand_judgement

HandleUnauthorized ==
  /\ last_auth_ok' = FALSE
  /\ last_status' = 401
  /\ last_forwarded' = FALSE
  /\ last_db_read' = FALSE
  /\ last_db_write' = FALSE
  /\ last_action' = "unauthorized"
  /\ prev_cand_judgement' = cand_judgement
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket, eval_page,
                 eval_next_cursor, query_filter, query_cursor, query_limit>>

HandleJudge(p, c, j) ==
  /\ p \in Products /\ c \in Candidates /\ j \in {"approved", "rejected"}
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "judge"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF review_status[p] = "completed" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF manual_added[p][c] = TRUE /\ j = "rejected" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF cand_judgement[p][c] = j THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = j]
  /\ UNCHANGED <<review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleAddManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "add_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" \/ cand_judgement[p][c] /= "none" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 201
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "approved"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = TRUE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "delete_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE IF review_status[p] = "completed" \/ manual_added[p][c] = FALSE THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "none"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = FALSE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleComplete(p) ==
  /\ p \in Products
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "complete"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE IF HasUnjudged(p) THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ review_status' = [review_status EXCEPT ![p] = "completed"]
  /\ UNCHANGED <<cand_judgement, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleSetBucket(w, b) ==
  /\ w \in Works /\ b \in Buckets
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "set_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = b]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteBucket(w) ==
  /\ w \in Works
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "delete_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = NULL]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleGetEvaluationRecords(f, cur, lim) ==
  /\ f \in (Buckets \cup {"any", "no_work"})
  /\ cur \in (Products \cup {0})
  /\ lim \in 1..Cardinality(Products)
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = FALSE
  /\ last_status' = 200
  /\ last_action' = "get_eval"
  /\ prev_cand_judgement' = cand_judgement
  /\ query_filter' = f
  /\ query_cursor' = cur
  /\ query_limit' = lim
  /\ eval_page' = BuildPage(f, cur, lim)
  /\ eval_next_cursor' = ExpectedNextCursor(f, cur, lim)
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket>>

HandleRegenerate(p, c, next_val) ==
  /\ p \in Products /\ c \in Candidates /\ next_val \in {"none", "unjudged"}
  /\ cand_judgement[p][c] \in {"none", "unjudged"}
  /\ last_action' = "regenerate"
  /\ prev_cand_judgement' = cand_judgement
  /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = next_val]
  /\ UNCHANGED <<last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
                 review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

Next ==
  \/ HandleUnauthorized
  \/ \E p \in Products, c \in Candidates, j \in {"approved", "rejected"}: HandleJudge(p, c, j)
  \/ \E p \in Products, c \in Candidates: HandleAddManualCharacter(p, c)
  \/ \E p \in Products, c \in Candidates: HandleDeleteManualCharacter(p, c)
  \/ \E p \in Products: HandleComplete(p)
  \/ \E w \in Works, b \in Buckets: HandleSetBucket(w, b)
  \/ \E w \in Works: HandleDeleteBucket(w)
  \/ \E f \in (Buckets \cup {"any", "no_work"}), cur \in (Products \cup {0}), lim \in 1..Cardinality(Products):
       HandleGetEvaluationRecords(f, cur, lim)
  \/ \E p \in Products, c \in Candidates, next_val \in {"none", "unjudged"}:
       HandleRegenerate(p, c, next_val)

BASIC1 ==
  (last_status /= 0 /\ last_auth_ok = FALSE) =>
    /\ last_status = 401
    /\ last_forwarded = FALSE
    /\ last_db_read = FALSE
    /\ last_db_write = FALSE

(* BASIC-1-FWD: 資格情報が一致する要求は確認用ハンドラーへ転送する。 *)
BASIC1_FWD ==
  (last_status /= 0 /\ last_auth_ok = TRUE) => last_forwarded = TRUE

REVIEW1 ==
  last_status = 200 =>
    /\ eval_page = BuildPage(query_filter, query_cursor, query_limit)
    /\ eval_next_cursor = ExpectedNextCursor(query_filter, query_cursor, query_limit)
    /\ Len(eval_page) <= query_limit
    /\ \A i \in 1..Len(eval_page):
         /\ review_status[eval_page[i].product_id] = "completed"
         /\ eval_page[i].bucket = ResolvedBucket(eval_page[i].work_id)
         /\ eval_page[i].bucket_source = ResolvedSource(eval_page[i].work_id)
         /\ MatchesFilter(eval_page[i].bucket, query_filter)
         /\ eval_page[i].product_id > query_cursor
         /\ eval_page[i].approved = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "approved" }
         /\ eval_page[i].rejected = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "rejected" }
    /\ \A i, j \in 1..Len(eval_page):
         i < j => eval_page[i].product_id < eval_page[j].product_id

CHAR3 ==
  last_action = "regenerate" =>
    \A p \in Products, c \in Candidates:
      prev_cand_judgement[p][c] \in {"approved", "rejected"} =>
        cand_judgement[p][c] = prev_cand_judgement[p][c]
====
```

**Tests**

<details>
<summary>Scenario: 認証成功時の一覧取得</summary>

```gherkin
@test @planned @authorized_products_returns_200
Scenario: 認証成功時の一覧取得
  Given 有効な Basic 認証ヘッダー
  When GET /api/v1/admin/products を呼ぶ
  Then レスポンスは 200 で items と next_cursor を返す
```

</details>

<details>
<summary>Scenario: 認証済み要求は後続ハンドラーへ転送する(spot)</summary>

```gherkin
@test @proved @spot_authorized_request_is_forwarded
Scenario: 認証済み要求は後続ハンドラーへ転送する(spot)
  Given Basic 資格情報が一致する要求
  When authorized_request_is_forwarded を評価する
  Then 転送済み応答のみが契約を満たす
```

</details>

<details>
<summary>Scenario: 認証済み要求が転送されない誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_auth_not_forwarded_rejected
Scenario: 認証済み要求が転送されない誤答を弾く(refute)
  Given Basic 資格情報が一致する要求が転送されない応答
  When authorized_request_is_forwarded の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

</details>

<details>
<summary>REVIEW-1: 確認完了商品の要求ページを解決済みバケット付きで重複なく返す。</summary>

```mermaid
flowchart LR
  review["product review status"] --> gate{"completed?"}
  gate -->|No| exclude["含めない"]
  gate -->|Yes| bucket["手動上書き優先 / 自動決定でバケット付与"]
  bucket --> filter["任意 bucket フィルタ + cursor/limit"]
  filter --> page["product_id ASC で重複なく返却"]
```

**Caption:** 評価データ抽出は確認完了商品だけを対象とし、手動上書き優先・自動決定で解決したバケット名と決定元を付けて要求ページを重複なく返す。

**Formal spec**

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L178-L192)

```rust
pub async fn require_admin_basic_auth(
    auth: State<AdminBasicAuth>,
    req: Request,
    next: Next,
) -> (response: Response)
    ensures
        unauthorized_request_returns_401_without_forwarding(req, auth.0, response),
        authorized_request_is_forwarded(req, auth.0, response),
;
```

[crates/domain/src/review.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/domain/src/review.rs#L366-L385)

```rust
pub fn resolve_work_bucket(
    work_id: Option<&WorkIdBytes>,
    manual_buckets: &Vec<ManualWorkBucket>,
    work_counts: &Vec<WorkProductCount>,
) -> (resolved: ResolvedWorkBucket)
    requires
        // Note: 手動バケット指定および作品別商品数は work_id ごとに一意である。
        manual_buckets_are_unique_by_work_id(manual_buckets@),
        work_counts_are_unique_by_work_id(work_counts@),
    ensures
        // Note: work_id が None なら null、手動指定があれば manual、なければ FNV-1a と商品数(未収録時 0)の決定的自動分類を返す。
        resolved_bucket_matches_manual_override_or_auto_rule(
            work_id,
            manual_buckets@,
            work_counts@,
            resolved,
        ),
;
```

[crates/domain/src/review.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/domain/src/review.rs#L390-L418)

```rust
pub fn select_evaluation_records_page(
    products: &Vec<EvaluationCandidateProduct>,
    manual_buckets: &Vec<ManualWorkBucket>,
    work_counts: &Vec<WorkProductCount>,
    query: &EvaluationRecordsQuerySpec,
) -> (page: EvaluationRecordsPage)
    requires
        // Note: 入力の product_id は昇順かつ重複がない。
        products_are_sorted_and_unique_by_id(products@),
        // Note: 手動バケット指定は work_id ごとに一意である。
        manual_buckets_are_unique_by_work_id(manual_buckets@),
        // Note: 作品別商品数は work_id ごとに一意である。
        work_counts_are_unique_by_work_id(work_counts@),
        // Note: limit は 1..=500 の範囲内である。
        evaluation_limit_is_in_range(query.limit),
    ensures
        // REVIEW-1: 確認完了商品の要求ページを解決済みバケット付きで重複なく返す。
        evaluation_page_contains_only_completed_matching_products_in_order(
            products@,
            manual_buckets@,
            work_counts@,
            *query,
            page,
        ),
;
```

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L195-L205)

```rust
pub async fn get_evaluation_records(
    state: State<AdminAppState>,
    query: RawQuery,
) -> (response: Response)
    ensures
        // Note: REVIEW-1 — クエリ不正は 400、DB 失敗は 500、成功時は state.0 のスナップショットに対する REVIEW-1 適合 200 応答のみ返す。
        evaluation_handler_returns_400_500_or_verified_200_page(state.0, query.0, response),
;
```

**Formal model**

[Planned TLA+ state model (baseline router: crates/app/src/http.rs)](https://github.com/blue-jam/rainbowshoes-v2/blob/e0b0128ec110624a5ac11072acb5c2bb37bda49f/crates/app/src/http.rs#L13-L21)

```tla
---- MODULE AdminReviewSystem ----
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Products,        \* 有限の自然数集合 1..N（product_id 昇順を表現）
  Works,           \* 有限の自然数集合 1..M
  Candidates,      \* 有限の候補集合
  Buckets,         \* {"popular", "few_shot", "exclude_from_training"}
  ProductWork,     \* [Products -> Works \cup {NULL}]
  WorkCount,       \* [Works -> 0..50]
  WorkHash,        \* [Works -> 0..99]（小規模検査で < 20 と >= 20 の両方を割り当てる）
  NULL

VARIABLES
  last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
  review_status, cand_judgement, manual_added, manual_bucket,
  eval_page, eval_next_cursor, query_filter, query_cursor, query_limit,
  last_action, prev_cand_judgement

AutoBucket(w, cnt) ==
  IF WorkHash[w] < 20 THEN "exclude_from_training"
  ELSE IF cnt >= 20 THEN "popular"
  ELSE "few_shot"

ResolvedBucket(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN manual_bucket[w]
  ELSE AutoBucket(w, WorkCount[w])

ResolvedSource(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN "manual"
  ELSE "auto"

MatchesFilter(b, f) ==
  \/ f = "any"
  \/ (f = "no_work" /\ b = NULL)
  \/ (f \in Buckets /\ b = f)

HasUnjudged(p) ==
  \E c \in Candidates: cand_judgement[p][c] = "unjudged"

EligibleIds(f, cur) ==
  { p \in Products :
      /\ review_status[p] = "completed"
      /\ p > cur
      /\ MatchesFilter(ResolvedBucket(ProductWork[p]), f) }

RECURSIVE SortedSeq(_)
SortedSeq(S) ==
  IF S = {} THEN << >>
  ELSE LET m == CHOOSE x \in S : \A y \in S : x <= y
       IN << m >> \o SortedSeq(S \ {m})

Prefix(seq, lim) ==
  IF Len(seq) <= lim THEN seq ELSE SubSeq(seq, 1, lim)

BuildPage(f, cur, lim) ==
  LET ids == Prefix(SortedSeq(EligibleIds(f, cur)), lim)
  IN [ i \in 1..Len(ids) |->
       [ product_id |-> ids[i],
         work_id |-> ProductWork[ids[i]],
         bucket |-> ResolvedBucket(ProductWork[ids[i]]),
         bucket_source |-> ResolvedSource(ProductWork[ids[i]]),
         approved |-> { c \in Candidates : cand_judgement[ids[i]][c] = "approved" },
         rejected |-> { c \in Candidates : cand_judgement[ids[i]][c] = "rejected" } ] ]

ExpectedNextCursor(f, cur, lim) ==
  LET all_ids == SortedSeq(EligibleIds(f, cur))
  IN IF Len(all_ids) > lim THEN all_ids[lim] ELSE NULL

Init ==
  /\ last_auth_ok = TRUE
  /\ last_status = 0
  /\ last_forwarded = FALSE
  /\ last_db_read = FALSE
  /\ last_db_write = FALSE
  /\ review_status = [p \in Products |-> "pending"]
  /\ cand_judgement \in [Products -> [Candidates -> {"none", "unjudged"}]]
  /\ manual_added = [p \in Products |-> [c \in Candidates |-> FALSE]]
  /\ manual_bucket = [w \in Works |-> NULL]
  /\ eval_page = << >>
  /\ eval_next_cursor = NULL
  /\ query_filter = "any"
  /\ query_cursor = 0
  /\ query_limit = 2
  /\ last_action = "init"
  /\ prev_cand_judgement = cand_judgement

HandleUnauthorized ==
  /\ last_auth_ok' = FALSE
  /\ last_status' = 401
  /\ last_forwarded' = FALSE
  /\ last_db_read' = FALSE
  /\ last_db_write' = FALSE
  /\ last_action' = "unauthorized"
  /\ prev_cand_judgement' = cand_judgement
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket, eval_page,
                 eval_next_cursor, query_filter, query_cursor, query_limit>>

HandleJudge(p, c, j) ==
  /\ p \in Products /\ c \in Candidates /\ j \in {"approved", "rejected"}
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "judge"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF review_status[p] = "completed" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF manual_added[p][c] = TRUE /\ j = "rejected" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF cand_judgement[p][c] = j THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = j]
  /\ UNCHANGED <<review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleAddManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "add_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" \/ cand_judgement[p][c] /= "none" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 201
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "approved"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = TRUE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "delete_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE IF review_status[p] = "completed" \/ manual_added[p][c] = FALSE THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "none"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = FALSE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleComplete(p) ==
  /\ p \in Products
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "complete"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE IF HasUnjudged(p) THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ review_status' = [review_status EXCEPT ![p] = "completed"]
  /\ UNCHANGED <<cand_judgement, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleSetBucket(w, b) ==
  /\ w \in Works /\ b \in Buckets
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "set_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = b]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteBucket(w) ==
  /\ w \in Works
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "delete_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = NULL]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleGetEvaluationRecords(f, cur, lim) ==
  /\ f \in (Buckets \cup {"any", "no_work"})
  /\ cur \in (Products \cup {0})
  /\ lim \in 1..Cardinality(Products)
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = FALSE
  /\ last_status' = 200
  /\ last_action' = "get_eval"
  /\ prev_cand_judgement' = cand_judgement
  /\ query_filter' = f
  /\ query_cursor' = cur
  /\ query_limit' = lim
  /\ eval_page' = BuildPage(f, cur, lim)
  /\ eval_next_cursor' = ExpectedNextCursor(f, cur, lim)
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket>>

HandleRegenerate(p, c, next_val) ==
  /\ p \in Products /\ c \in Candidates /\ next_val \in {"none", "unjudged"}
  /\ cand_judgement[p][c] \in {"none", "unjudged"}
  /\ last_action' = "regenerate"
  /\ prev_cand_judgement' = cand_judgement
  /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = next_val]
  /\ UNCHANGED <<last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
                 review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

Next ==
  \/ HandleUnauthorized
  \/ \E p \in Products, c \in Candidates, j \in {"approved", "rejected"}: HandleJudge(p, c, j)
  \/ \E p \in Products, c \in Candidates: HandleAddManualCharacter(p, c)
  \/ \E p \in Products, c \in Candidates: HandleDeleteManualCharacter(p, c)
  \/ \E p \in Products: HandleComplete(p)
  \/ \E w \in Works, b \in Buckets: HandleSetBucket(w, b)
  \/ \E w \in Works: HandleDeleteBucket(w)
  \/ \E f \in (Buckets \cup {"any", "no_work"}), cur \in (Products \cup {0}), lim \in 1..Cardinality(Products):
       HandleGetEvaluationRecords(f, cur, lim)
  \/ \E p \in Products, c \in Candidates, next_val \in {"none", "unjudged"}:
       HandleRegenerate(p, c, next_val)

BASIC1 ==
  (last_status /= 0 /\ last_auth_ok = FALSE) =>
    /\ last_status = 401
    /\ last_forwarded = FALSE
    /\ last_db_read = FALSE
    /\ last_db_write = FALSE

BASIC1_FWD ==
  (last_status /= 0 /\ last_auth_ok = TRUE) => last_forwarded = TRUE

(* REVIEW-1: 確認完了商品の要求ページを解決済みバケット付きで重複なく返す。 *)
REVIEW1 ==
  last_status = 200 =>
    /\ eval_page = BuildPage(query_filter, query_cursor, query_limit)
    /\ eval_next_cursor = ExpectedNextCursor(query_filter, query_cursor, query_limit)
    /\ Len(eval_page) <= query_limit
    /\ \A i \in 1..Len(eval_page):
         /\ review_status[eval_page[i].product_id] = "completed"
         /\ eval_page[i].bucket = ResolvedBucket(eval_page[i].work_id)
         /\ eval_page[i].bucket_source = ResolvedSource(eval_page[i].work_id)
         /\ MatchesFilter(eval_page[i].bucket, query_filter)
         /\ eval_page[i].product_id > query_cursor
         /\ eval_page[i].approved = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "approved" }
         /\ eval_page[i].rejected = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "rejected" }
    /\ \A i, j \in 1..Len(eval_page):
         i < j => eval_page[i].product_id < eval_page[j].product_id

CHAR3 ==
  last_action = "regenerate" =>
    \A p \in Products, c \in Candidates:
      prev_cand_judgement[p][c] \in {"approved", "rejected"} =>
        cand_judgement[p][c] = prev_cand_judgement[p][c]
====
```

**Tests**

<details>
<summary>Scenario: completed と pending と3バケットと作品未付与混在時の評価データ抽出</summary>

```gherkin
@test @planned @evaluation_records_match_completed_selection_exactly
Scenario: completed と pending と3バケットと作品未付与混在時の評価データ抽出
  Given 商品Aはcompletedで作品の解決済みバケットがpopular
  And 商品Bはpending
  And 商品Cはcompletedで作品の解決済みバケットがexclude_from_training
  And 商品Dはcompletedで作品の解決済みバケットがfew_shot
  And 商品Eはcompletedでwork_idがNULL
  When GET /api/v1/admin/evaluation/records?limit=500 を呼ぶ
  Then 商品Aはbucket=popularで含まれる
  And 商品Cはbucket=exclude_from_trainingで含まれる
  And 商品Dはbucket=few_shotで含まれる
  And 商品Eはbucket=nullで含まれる
  And 商品Bは含まれない
  And product_idの重複はない
```

</details>

<details>
<summary>Scenario: 手動上書きが自動決定より優先され解除で自動に戻る</summary>

```gherkin
@test @planned @manual_bucket_override_takes_precedence_over_auto_rule
Scenario: 手動上書きが自動決定より優先され解除で自動に戻る
  Given 自動決定ではfew_shotになる作品Wの確認完了商品がある
  When PUT /api/v1/admin/evaluation/buckets/{W} で popular を設定する
  And GET /api/v1/admin/evaluation/records?bucket=popular を呼ぶ
  Then 作品Wの確認完了商品が bucket=popular, bucket_source=manual で含まれる
  When DELETE /api/v1/admin/evaluation/buckets/{W} で上書きを解除する
  And GET /api/v1/admin/evaluation/records?bucket=few_shot を呼ぶ
  Then 作品Wの確認完了商品が bucket=few_shot, bucket_source=auto で含まれる
```

</details>

<details>
<summary>Scenario: 複数ページのカーソルページングで重複も欠落もない</summary>

```gherkin
@test @planned @evaluation_records_cursor_paging_has_no_gaps_or_duplicates
Scenario: 複数ページのカーソルページングで重複も欠落もない
  Given 確認完了商品が5件ある
  When GET /api/v1/admin/evaluation/records?limit=2 を next_cursor が null になるまで繰り返す
  Then 3ページで合計5件が product_id 昇順かつ重複なしで得られる
```

</details>

<details>
<summary>Scenario: 未判定候補が残る商品の確認完了は409で拒否され完了済み変更も409</summary>

```gherkin
@test @planned @review_state_transitions_enforce_409_conflicts
Scenario: 未判定候補が残る商品の確認完了は409で拒否され完了済み変更も409
  Given 商品Pに未判定のキャラクター候補または団体候補がある
  When POST /api/v1/admin/products/{P}/complete を呼ぶ
  Then レスポンスは 409
  When 全候補を承認または却下し POST /api/v1/admin/products/{P}/complete を呼ぶ
  Then レスポンスは 204
  When 完了済み商品Pに approve・reject・候補外追加のいずれかを呼ぶ
  Then レスポンスは 409
```

</details>

<details>
<summary>Scenario: 未完了商品では誤クリックの判定変更や手動追加の取り消しができ完了後は409</summary>

```gherkin
@test @planned @pending_review_allows_misclick_correction_until_completed
Scenario: 未完了商品では誤クリックの判定変更や手動追加の取り消しができ完了後は409
  Given 未完了商品Pにキャラクター候補C1がある
  When C1を承認し続けてC1を却下へ切り替える
  Then いずれも 204 で最新判定が rejected になる
  When 候補外キャラクターC2を追加し続けて DELETE /api/v1/admin/products/{P}/characters/{C2} で取り消す
  Then 追加は 201、取り消しは 204 で商品PからC2が削除される
  When 商品Pを完了にした後にC1の承認・却下またはC2の削除を呼ぶ
  Then レスポンスは 409
```

</details>

<details>
<summary>Scenario: 既存キャラクターの重複追加は409を返す</summary>

```gherkin
@test @planned @duplicate_manual_character_add_returns_409
Scenario: 既存キャラクターの重複追加は409を返す
  Given 商品PにキャラクターCが既に候補または人手追加済みである
  When POST /api/v1/admin/products/{P}/characters に character_id=C を送る
  Then レスポンスは 409
```

</details>

<details>
<summary>Scenario: 生クエリ文字列の抽象ビュー変換(spot)</summary>

```gherkin
@test @proved @spot_raw_query_view
Scenario: 生クエリ文字列の抽象ビュー変換(spot)
  Given None と Some のクエリ文字列
  When raw_query_view を評価する
  Then None は None、Some は文字列ビューへ写像される
```

</details>

<details>
<summary>Scenario: 評価ハンドラーの400と500分岐(spot)</summary>

```gherkin
@test @proved @spot_evaluation_handler_400_and_500_branches
Scenario: 評価ハンドラーの400と500分岐(spot)
  Given 不正クエリおよび DB スナップショット失敗状態
  When evaluation_handler_returns_400_500_or_verified_200_page を評価する
  Then クエリ不正は 400、DB 失敗は 500 のみが契約を満たす
```

</details>

<details>
<summary>Scenario: 評価ハンドラーの200分岐(spot)</summary>

```gherkin
@test @proved @spot_evaluation_handler_200_branch
Scenario: 評価ハンドラーの200分岐(spot)
  Given 有効クエリと読み込み済みスナップショット
  When evaluation_handler_returns_400_500_or_verified_200_page を評価する
  Then REVIEW-1 適合ページを返す 200 応答のみが契約を満たす
```

</details>

<details>
<summary>Scenario: 評価スナップショットの前提条件検証(spot)</summary>

```gherkin
@test @proved @spot_snapshot_is_well_formed
Scenario: 評価スナップショットの前提条件検証(spot)
  Given 昇順・一意なスナップショットと重複・逆順を含む不正スナップショット
  When snapshot_is_well_formed を評価する
  Then 整形式なスナップショットのみ真となる
```

</details>

<details>
<summary>Scenario: 不正クエリで400以外を返す誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_invalid_query_non_400_rejected
Scenario: 不正クエリで400以外を返す誤答を弾く(refute)
  Given パース不能なクエリに対する 400 以外の応答
  When evaluation_handler_returns_400_500_or_verified_200_page の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: DB読込失敗で500以外を返す誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_db_error_non_500_rejected
Scenario: DB読込失敗で500以外を返す誤答を弾く(refute)
  Given DB スナップショット失敗に対する 500 以外の応答
  When evaluation_handler_returns_400_500_or_verified_200_page の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: limit範囲外で200を返す誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_out_of_range_limit_200_rejected
Scenario: limit範囲外で200を返す誤答を弾く(refute)
  Given limit=0 のクエリに対する 200 応答
  When evaluation_handler_returns_400_500_or_verified_200_page の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 未完了商品を含む200応答の誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_invalid_page_200_rejected
Scenario: 未完了商品を含む200応答の誤答を弾く(refute)
  Given pending 商品を含む 200 応答
  When evaluation_handler_returns_400_500_or_verified_200_page の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 未整列スナップショットの誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_unsorted_snapshot_rejected
Scenario: 未整列スナップショットの誤答を弾く(refute)
  Given product_id が降順のスナップショット
  When snapshot_is_well_formed の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 重複手動バケットスナップショットの誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_duplicate_manual_bucket_snapshot_rejected
Scenario: 重複手動バケットスナップショットの誤答を弾く(refute)
  Given 同一 work_id が重複する manual_buckets を持つスナップショット
  When snapshot_is_well_formed の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 重複作品商品数スナップショットの誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_duplicate_work_count_snapshot_rejected
Scenario: 重複作品商品数スナップショットの誤答を弾く(refute)
  Given 同一 work_id が重複する work_counts を持つスナップショット
  When snapshot_is_well_formed の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: バケット決定と上限の定数仕様(spot)</summary>

```gherkin
@test @proved @spot_constants_match_specification
Scenario: バケット決定と上限の定数仕様(spot)
  Given FNV-1a 定数と評価バケットしきい値定数
  When 定数値を検証する
  Then 承認済み仕様の定数と完全に一致する
```

</details>

<details>
<summary>Scenario: FNV-1a 64bitのバイト列決定性(spot)</summary>

```gherkin
@test @proved @spot_fnv1a_64_step_and_work_id_byte_level
Scenario: FNV-1a 64bitのバイト列決定性(spot)
  Given 16 バイト UUID ベクトル
  When fnv1a_64_step と fnv1a_64_work_id を評価する
  Then 既知テストベクトルおよび mod 100 境界値と一致する
```

</details>

<details>
<summary>Scenario: 自動バケット決定の境界条件(spot)</summary>

```gherkin
@test @proved @spot_auto_work_bucket_boundaries
Scenario: 自動バケット決定の境界条件(spot)
  Given hash % 100 の 19/20 境界と商品数の 19/20 境界
  When auto_work_bucket を評価する
  Then exclude_from_training・popular・few_shot が境界どおり分類される
```

</details>

<details>
<summary>Scenario: 手動バケットと作品商品数の検索ヘルパ(spot)</summary>

```gherkin
@test @proved @spot_lookup_helpers_manual_and_work_counts
Scenario: 手動バケットと作品商品数の検索ヘルパ(spot)
  Given 空列・先頭一致・後方一致・未登録の入力列
  When find_manual_bucket と find_work_product_count を評価する
  Then 未登録時は None および 0 を返し一致時は登録値を返す
```

</details>

<details>
<summary>Scenario: バケット解決のNone・手動優先・自動決定(spot)</summary>

```gherkin
@test @proved @spot_resolved_work_bucket_none_manual_and_auto
Scenario: バケット解決のNone・手動優先・自動決定(spot)
  Given work_id なし・手動上書きあり・自動決定のみの入力
  When resolved_bucket_matches_manual_override_or_auto_rule を評価する
  Then 手動上書きが自動分類より優先され None は null となる
```

</details>

<details>
<summary>Scenario: 一意性・昇順・limit範囲の前提条件(spot)</summary>

```gherkin
@test @proved @spot_preconditions_uniqueness_sorting_and_limit
Scenario: 一意性・昇順・limit範囲の前提条件(spot)
  Given 境界値 0/1/500/501 と重複・逆順列
  When 前提条件 spec 関数群を評価する
  Then 正当な入力のみ真となり境界外・重複・逆順は偽となる
```

</details>

<details>
<summary>Scenario: バケットフィルタとカーソル適格性(spot)</summary>

```gherkin
@test @proved @spot_bucket_filter_cursor_and_eligibility
Scenario: バケットフィルタとカーソル適格性(spot)
  Given Any/NoWork/各バケットフィルタとカーソル境界
  When bucket_matches_filter と product_is_eligible_for_evaluation を評価する
  Then completed・cursor 超過・フィルタ一致の商品のみ適格となる
```

</details>

<details>
<summary>Scenario: 混在データのページ選択とsource_index保持(spot)</summary>

```gherkin
@test @proved @spot_page_selection_filters_and_source_index
Scenario: 混在データのページ選択とsource_index保持(spot)
  Given pending・completed・作品未付与・手動上書き混在の商品列
  When eligible_evaluation_products_from を評価する
  Then 適格商品のみが元の source_index 付きで昇順に選ばれる
```

</details>

<details>
<summary>Scenario: limit一致・超過時のページングとnext_cursor(spot)</summary>

```gherkin
@test @proved @spot_page_selection_exact_limit_vs_overflow_and_next_cursor
Scenario: limit一致・超過時のページングとnext_cursor(spot)
  Given 件数が limit 未満・ちょうど・超過となる適格商品列
  When evaluation_page_contains_only_completed_matching_products_in_order を評価する
  Then 超過時のみ末尾 product_id が next_cursor に設定される
```

</details>

<details>
<summary>Scenario: hash mod 100 == 20 を除外扱いする誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_hash_percent_20_not_excluded
Scenario: hash mod 100 == 20 を除外扱いする誤答を弾く(refute)
  Given hash % 100 == 20 の work_id
  When ExcludeFromTraining と主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 商品数19をpopular扱いする誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_count_19_not_popular
Scenario: 商品数19をpopular扱いする誤答を弾く(refute)
  Given 商品数 19 の作品
  When Popular と主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 手動上書きを無視する誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_manual_override_beats_auto
Scenario: 手動上書きを無視する誤答を弾く(refute)
  Given 手動上書き Popular がある作品
  When 自動分類 ExcludeFromTraining を返すと主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: work_id Noneにバケットを付ける誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_none_work_id_has_no_bucket
Scenario: work_id Noneにバケットを付ける誤答を弾く(refute)
  Given work_id が None の商品
  When 自動バケット FewShot を返すと主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: limit 0 を許可する誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_limit_zero_rejected
Scenario: limit 0 を許可する誤答を弾く(refute)
  Given limit = 0
  When evaluation_limit_is_in_range(0) を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: limit 501 を許可する誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_limit_501_rejected
Scenario: limit 501 を許可する誤答を弾く(refute)
  Given limit = 501
  When evaluation_limit_is_in_range(501) を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: pending商品を含める誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_pending_product_not_selected
Scenario: pending商品を含める誤答を弾く(refute)
  Given pending 商品を含む評価ページ
  When REVIEW-1 適合を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: cursorと同値のproduct_idを含める誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_cursor_equal_not_selected
Scenario: cursorと同値のproduct_idを含める誤答を弾く(refute)
  Given product_id == cursor
  When product_is_after_cursor の成立を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: limitちょうどでnext_cursorを返す誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_exact_limit_has_no_next_cursor
Scenario: limitちょうどでnext_cursorを返す誤答を弾く(refute)
  Given 適格件数 == limit で next_cursor が Some のページ
  When REVIEW-1 適合を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 件数超過でnext_cursorがNoneの誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_overflow_requires_next_cursor
Scenario: 件数超過でnext_cursorがNoneの誤答を弾く(refute)
  Given 適格件数 > limit で next_cursor が None のページ
  When REVIEW-1 適合を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: source_indexずれの誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_wrong_source_index_rejected
Scenario: source_indexずれの誤答を弾く(refute)
  Given 元の位置と異なる source_index を持つページ
  When REVIEW-1 適合を主張する
  Then Verus 検証が反証して拒否する
```

</details>

<details>
<summary>Scenario: 逆順ページの誤答を弾く(refute)</summary>

```gherkin
@test @proved @refute_out_of_order_page_rejected
Scenario: 逆順ページの誤答を弾く(refute)
  Given product_id が降順に並んだページ
  When REVIEW-1 適合を主張する
  Then Verus 検証が反証して拒否する
```

</details>

</details>

<details>
<summary>CHAR-3: 人が確定または却下した結果は自動判定で上書きしない。</summary>

```mermaid
flowchart LR
  judged["judgement != NULL の行<br>(承認/却下/人手追加)"] --> save["候補再生成 save"]
  save --> keep["更新も削除もしない"]
```

**Caption:** 人手判定済み行および候補外から人手追加した `approved` 行は、候補再生成で不変のまま維持し、管理確認 API から自動再生成は呼ばない。

**Formal spec**

[crates/app/src/admin.rs](https://github.com/blue-jam/rainbowshoes-v2/blob/3c77ced9b9819339631b457bca66ec8b4ca9bf9d/crates/app/src/admin.rs#L178-L192)

```rust
pub async fn require_admin_basic_auth(
    auth: State<AdminBasicAuth>,
    req: Request,
    next: Next,
) -> (response: Response)
    ensures
        unauthorized_request_returns_401_without_forwarding(req, auth.0, response),
        authorized_request_is_forwarded(req, auth.0, response),
;
```

[Existing CHAR-3 DB preservation layer: crates/app/src/candidate_store.rs (domain planner: crates/domain/src/candidate.rs)](https://github.com/blue-jam/rainbowshoes-v2/blob/e0b0128ec110624a5ac11072acb5c2bb37bda49f/crates/app/src/candidate_store.rs#L276-L316)

```rust
pub fn plan_candidate_changes(
    stored: &Vec<StoredCandidate>,
    found: &Vec<Candidate>,
) -> (changes: Vec<CandidateChange>)
    requires
        // Note: 既存行と新規候補に重複がない。
        no_stored_pair_is_listed_twice(stored@),
        no_pair_is_listed_twice(found@),
    ensures
        // CHAR-3: 人が確定または却下した結果は自動判定で上書きしない。
        judged_rows_are_left_alone(stored@, changes@),
;
```

**Formal model**

[Planned TLA+ state model (baseline router: crates/app/src/http.rs)](https://github.com/blue-jam/rainbowshoes-v2/blob/e0b0128ec110624a5ac11072acb5c2bb37bda49f/crates/app/src/http.rs#L13-L21)

```tla
---- MODULE AdminReviewSystem ----
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Products,        \* 有限の自然数集合 1..N（product_id 昇順を表現）
  Works,           \* 有限の自然数集合 1..M
  Candidates,      \* 有限の候補集合
  Buckets,         \* {"popular", "few_shot", "exclude_from_training"}
  ProductWork,     \* [Products -> Works \cup {NULL}]
  WorkCount,       \* [Works -> 0..50]
  WorkHash,        \* [Works -> 0..99]（小規模検査で < 20 と >= 20 の両方を割り当てる）
  NULL

VARIABLES
  last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
  review_status, cand_judgement, manual_added, manual_bucket,
  eval_page, eval_next_cursor, query_filter, query_cursor, query_limit,
  last_action, prev_cand_judgement

AutoBucket(w, cnt) ==
  IF WorkHash[w] < 20 THEN "exclude_from_training"
  ELSE IF cnt >= 20 THEN "popular"
  ELSE "few_shot"

ResolvedBucket(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN manual_bucket[w]
  ELSE AutoBucket(w, WorkCount[w])

ResolvedSource(w) ==
  IF w = NULL THEN NULL
  ELSE IF manual_bucket[w] /= NULL THEN "manual"
  ELSE "auto"

MatchesFilter(b, f) ==
  \/ f = "any"
  \/ (f = "no_work" /\ b = NULL)
  \/ (f \in Buckets /\ b = f)

HasUnjudged(p) ==
  \E c \in Candidates: cand_judgement[p][c] = "unjudged"

EligibleIds(f, cur) ==
  { p \in Products :
      /\ review_status[p] = "completed"
      /\ p > cur
      /\ MatchesFilter(ResolvedBucket(ProductWork[p]), f) }

RECURSIVE SortedSeq(_)
SortedSeq(S) ==
  IF S = {} THEN << >>
  ELSE LET m == CHOOSE x \in S : \A y \in S : x <= y
       IN << m >> \o SortedSeq(S \ {m})

Prefix(seq, lim) ==
  IF Len(seq) <= lim THEN seq ELSE SubSeq(seq, 1, lim)

BuildPage(f, cur, lim) ==
  LET ids == Prefix(SortedSeq(EligibleIds(f, cur)), lim)
  IN [ i \in 1..Len(ids) |->
       [ product_id |-> ids[i],
         work_id |-> ProductWork[ids[i]],
         bucket |-> ResolvedBucket(ProductWork[ids[i]]),
         bucket_source |-> ResolvedSource(ProductWork[ids[i]]),
         approved |-> { c \in Candidates : cand_judgement[ids[i]][c] = "approved" },
         rejected |-> { c \in Candidates : cand_judgement[ids[i]][c] = "rejected" } ] ]

ExpectedNextCursor(f, cur, lim) ==
  LET all_ids == SortedSeq(EligibleIds(f, cur))
  IN IF Len(all_ids) > lim THEN all_ids[lim] ELSE NULL

Init ==
  /\ last_auth_ok = TRUE
  /\ last_status = 0
  /\ last_forwarded = FALSE
  /\ last_db_read = FALSE
  /\ last_db_write = FALSE
  /\ review_status = [p \in Products |-> "pending"]
  /\ cand_judgement \in [Products -> [Candidates -> {"none", "unjudged"}]]
  /\ manual_added = [p \in Products |-> [c \in Candidates |-> FALSE]]
  /\ manual_bucket = [w \in Works |-> NULL]
  /\ eval_page = << >>
  /\ eval_next_cursor = NULL
  /\ query_filter = "any"
  /\ query_cursor = 0
  /\ query_limit = 2
  /\ last_action = "init"
  /\ prev_cand_judgement = cand_judgement

HandleUnauthorized ==
  /\ last_auth_ok' = FALSE
  /\ last_status' = 401
  /\ last_forwarded' = FALSE
  /\ last_db_read' = FALSE
  /\ last_db_write' = FALSE
  /\ last_action' = "unauthorized"
  /\ prev_cand_judgement' = cand_judgement
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket, eval_page,
                 eval_next_cursor, query_filter, query_cursor, query_limit>>

HandleJudge(p, c, j) ==
  /\ p \in Products /\ c \in Candidates /\ j \in {"approved", "rejected"}
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "judge"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF review_status[p] = "completed" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF manual_added[p][c] = TRUE /\ j = "rejected" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE IF cand_judgement[p][c] = j THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = j]
  /\ UNCHANGED <<review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleAddManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "add_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" \/ cand_judgement[p][c] /= "none" THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 201
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "approved"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = TRUE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteManualCharacter(p, c) ==
  /\ p \in Products /\ c \in Candidates
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "delete_manual"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF cand_judgement[p][c] = "none" THEN
       /\ last_status' = 404
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE IF review_status[p] = "completed" \/ manual_added[p][c] = FALSE THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<cand_judgement, manual_added>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = "none"]
       /\ manual_added' = [manual_added EXCEPT ![p][c] = FALSE]
  /\ UNCHANGED <<review_status, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleComplete(p) ==
  /\ p \in Products
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_action' = "complete"
  /\ prev_cand_judgement' = cand_judgement
  /\ IF review_status[p] = "completed" THEN
       /\ last_status' = 204
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE IF HasUnjudged(p) THEN
       /\ last_status' = 409
       /\ last_db_write' = FALSE
       /\ UNCHANGED <<review_status>>
     ELSE
       /\ last_status' = 204
       /\ last_db_write' = TRUE
       /\ review_status' = [review_status EXCEPT ![p] = "completed"]
  /\ UNCHANGED <<cand_judgement, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleSetBucket(w, b) ==
  /\ w \in Works /\ b \in Buckets
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "set_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = b]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleDeleteBucket(w) ==
  /\ w \in Works
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = TRUE
  /\ last_status' = 204
  /\ last_action' = "delete_bucket"
  /\ prev_cand_judgement' = cand_judgement
  /\ manual_bucket' = [manual_bucket EXCEPT ![w] = NULL]
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

HandleGetEvaluationRecords(f, cur, lim) ==
  /\ f \in (Buckets \cup {"any", "no_work"})
  /\ cur \in (Products \cup {0})
  /\ lim \in 1..Cardinality(Products)
  /\ last_auth_ok' = TRUE
  /\ last_forwarded' = TRUE
  /\ last_db_read' = TRUE
  /\ last_db_write' = FALSE
  /\ last_status' = 200
  /\ last_action' = "get_eval"
  /\ prev_cand_judgement' = cand_judgement
  /\ query_filter' = f
  /\ query_cursor' = cur
  /\ query_limit' = lim
  /\ eval_page' = BuildPage(f, cur, lim)
  /\ eval_next_cursor' = ExpectedNextCursor(f, cur, lim)
  /\ UNCHANGED <<review_status, cand_judgement, manual_added, manual_bucket>>

HandleRegenerate(p, c, next_val) ==
  /\ p \in Products /\ c \in Candidates /\ next_val \in {"none", "unjudged"}
  /\ cand_judgement[p][c] \in {"none", "unjudged"}
  /\ last_action' = "regenerate"
  /\ prev_cand_judgement' = cand_judgement
  /\ cand_judgement' = [cand_judgement EXCEPT ![p][c] = next_val]
  /\ UNCHANGED <<last_auth_ok, last_status, last_forwarded, last_db_read, last_db_write,
                 review_status, manual_added, manual_bucket, eval_page, eval_next_cursor,
                 query_filter, query_cursor, query_limit>>

Next ==
  \/ HandleUnauthorized
  \/ \E p \in Products, c \in Candidates, j \in {"approved", "rejected"}: HandleJudge(p, c, j)
  \/ \E p \in Products, c \in Candidates: HandleAddManualCharacter(p, c)
  \/ \E p \in Products, c \in Candidates: HandleDeleteManualCharacter(p, c)
  \/ \E p \in Products: HandleComplete(p)
  \/ \E w \in Works, b \in Buckets: HandleSetBucket(w, b)
  \/ \E w \in Works: HandleDeleteBucket(w)
  \/ \E f \in (Buckets \cup {"any", "no_work"}), cur \in (Products \cup {0}), lim \in 1..Cardinality(Products):
       HandleGetEvaluationRecords(f, cur, lim)
  \/ \E p \in Products, c \in Candidates, next_val \in {"none", "unjudged"}:
       HandleRegenerate(p, c, next_val)

BASIC1 ==
  (last_status /= 0 /\ last_auth_ok = FALSE) =>
    /\ last_status = 401
    /\ last_forwarded = FALSE
    /\ last_db_read = FALSE
    /\ last_db_write = FALSE

BASIC1_FWD ==
  (last_status /= 0 /\ last_auth_ok = TRUE) => last_forwarded = TRUE

REVIEW1 ==
  last_status = 200 =>
    /\ eval_page = BuildPage(query_filter, query_cursor, query_limit)
    /\ eval_next_cursor = ExpectedNextCursor(query_filter, query_cursor, query_limit)
    /\ Len(eval_page) <= query_limit
    /\ \A i \in 1..Len(eval_page):
         /\ review_status[eval_page[i].product_id] = "completed"
         /\ eval_page[i].bucket = ResolvedBucket(eval_page[i].work_id)
         /\ eval_page[i].bucket_source = ResolvedSource(eval_page[i].work_id)
         /\ MatchesFilter(eval_page[i].bucket, query_filter)
         /\ eval_page[i].product_id > query_cursor
         /\ eval_page[i].approved = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "approved" }
         /\ eval_page[i].rejected = { c \in Candidates : cand_judgement[eval_page[i].product_id][c] = "rejected" }
    /\ \A i, j \in 1..Len(eval_page):
         i < j => eval_page[i].product_id < eval_page[j].product_id

(* CHAR-3: 人が確定または却下した結果は自動判定で上書きしない。 *)
CHAR3 ==
  last_action = "regenerate" =>
    \A p \in Products, c \in Candidates:
      prev_cand_judgement[p][c] \in {"approved", "rejected"} =>
        cand_judgement[p][c] = prev_cand_judgement[p][c]
====
```

**Tests**

<details>
<summary>Scenario: 判定済み候補と人手追加行は候補再生成で不変</summary>

```gherkin
@test @planned @judged_rows_stay_unchanged_after_candidate_regeneration
Scenario: 判定済み候補と人手追加行は候補再生成で不変
  Given judgement が approved の候補行と added_manually が true の人手追加行
  When 候補再生成ジョブを実行する
  Then どちらの行も更新も削除もされない
```

</details>

</details>

# Glossary

<details>
<summary>Glossary</summary>

Shared vocabulary for humans and agents.

## Terms

**対象**:
`/admin` 画面、`/api/v1/admin` API、Basic 認証、評価データ選定（自動決定＋手動上書き・分布確認）をこの段階で実装する。

**対象外**:
総当たり制限、Firebase 認証、商品画像の取得・表示・判定、本番認証情報・評価データの外部送信、B2/Coolify 操作や本番デプロイはこの段階で扱わない。

**システム図**:
管理者ブラウザ → web(`/admin` および `/admin` Basic 認証配下の内部プロキシ `/admin/api/{path}`) → 内部網 `${API_INTERNAL_URL}/api/v1/admin/{path}`（クエリ維持の 1:1 転送、`.`/`..` 等のパストラバーサルは `400` 拒否、`API_INTERNAL_URL` 既定値は compose で `http://api:8080`、ローカルで `http://127.0.0.1:8080`）→ PostgreSQL、かつ管理者ブラウザ → api 直接呼び出しの両経路で Basic 認証を確認する。

**画面遷移**:
`/admin`（確認対象商品一覧・ステータス絞り込み・評価データサマリー・作品バケット分布と手動上書き/自動戻し UI） → `/admin/products/:id`（商品名・本文・一致語強調・候補の承認/却下・候補外キャラクター検索/追加・確認完了） → 確認完了後に `/admin` へ戻る遷移とする。画面からの動的 GET・変更系リクエストはすべて `/admin/api/**` 経由とする。

**エラー応答と評価順序**:
API および Web (`/admin` ミドルウェア・`/admin/api/**`) のすべてのエラー応答（DB・内部障害の `500` を含む）は RFC 9457 (`application/problem+json`: `type`, `title`, `status`, `detail`, `instance`) とする。判定順序は `503`（Web 環境変数不正時のフェイルクローズ）→ `401`（Basic 認証失敗、DB・ボディ・Content-Type より最優先、`WWW-Authenticate: Basic realm="admin"` を付与、資格情報を含まない失敗ログを出力）→ `403`（Web `/admin/api/**` 変更系の `Origin` 欠落・`ADMIN_ALLOWED_ORIGIN` 不一致）→ `415`（API の `require_json_content_type` ミドルウェアによる `POST`/`PUT` のメディアタイプ検証。RFC 9110 に従い `type/subtype` を ASCII 大文字小文字無視で `application/json` と照合し `; charset=utf-8` 等のパラメータを許容、欠落・不正形式・他メディアタイプは `415`。ハンドラー extractor より前で実行）→ `400`（カスタム extractor または `RawQuery`/`Bytes` 明示パースによる不正 UUID・範囲外 `limit`・未知/重複クエリ・`GET /characters` の `query` 以外の空文字パラメータ・不正 JSON・余剰フィールド `deny_unknown_fields`、`422` や `text/plain` にしない）→ `404`（商品/候補/キャラ/作品が存在しない）→ `409`（競合・状態違反）とする。

**API一覧**:
- `GET /api/v1/admin/products?status&cursor&limit`: `200/400/401`。`status` は任意 (`pending`|`completed`)、`cursor` は前回最後の `product_id` UUID、`limit` は `1..=100` (既定 50)。`product_id ASC` で `limit + 1` 先読みにより `{ items: [{ product_id, name, work_id, work_name, review_status, candidate_count, unjudged_count, completed_at, completed_by }], next_cursor }` を返す（後続がなければ `next_cursor = null`）。`candidate_count` は `product_characters` + `product_groups` の総数（`added_manually = true` を含む）、`unjudged_count` は両テーブルで `judgement IS NULL` の件数。
- `GET /api/v1/admin/products/{product_id}`: `200/400/401/404`。`{ product_id, name, detail_text, work_id, work_name, review_status, completed_at, completed_by, candidates: [{ subject, subject_type, name, term, kind, field, judgement, judged_at, added_manually }], highlights: [{ field, start, end, term }] }` を返す。`detail_text` は `candidate_source` と同一規則（不在時は `null`）、`subject_type` は `"character" | "group"`、`candidates[].name` は `characters.name`（キャラクター候補）または `character_groups.name`（団体候補）、`candidates` は `subject_type ASC, subject ASC` で整列（団体候補の `added_manually` は常に `false`）。
- `GET /api/v1/admin/characters?query&work_id&cursor&limit`: `200/400/401`。`query`（空・空白のみは未指定扱い。非空時は NFKC 正規化・前後空白除去・`LIKE` ワイルドカード `%`, `_`, `\` を `ESCAPE '\'` でエスケープし `characters.name`・`characters.normalized_name`・`character_aliases.name` を大文字小文字無視で部分一致検索）、`work_id`（任意 UUID、`characters.work_id` または `character_works.work_id` のいずれかに一致）、`cursor`（前回最後の `character_id` UUID）、`limit` (`1..=100`, 既定 20)。`character_id ASC` で `limit + 1` 先読み・1 キャラクター 1 行とし、`{ items: [{ character_id, name, works: [{ work_id, work_name }], aliases }], next_cursor }` を返す（後続がなければ `next_cursor = null`、`works` は主作品と `character_works` の和集合を重複排除し `work_id ASC`、`aliases` は `character_aliases.name` を昇順）。
- `POST /api/v1/admin/products/{product_id}/candidates/{subject}/approve` と `.../reject`: `204/400/401/404/409/415`。`Content-Type: application/json`（パラメータ許容）必須、body は 0 バイト（または ASCII 空白除去後空）または余剰フィールドなしの `{}`（`deny_unknown_fields`）のみ受理し、それ以外は `400`。`products` 行を `FOR UPDATE` でロックして直列化する。`subject` は `product_characters.character_id` または `product_groups.group_id`（UUIDv7 で一意だが、万一両テーブルに同一 UUID が存在する破損状態では `409`）。未完了商品での通常候補（`added_manually = false` および団体候補）に対する承認/却下の切り替えおよび同値再実行はいずれも `204`（変更時は `judged_at = now()`, `updated_at = now()` を更新）。手動追加行 (`added_manually = true`) への `/reject` は `409`（取り消しは `DELETE` を使用）。完了済み商品への実行は同値含め `409`。
- `POST /api/v1/admin/products/{product_id}/characters`: `201/400/401/404/409/415`。`Content-Type: application/json`（パラメータ許容）必須、body `{"character_id":"<UUID>"}`（`deny_unknown_fields`）。`products` 行を `FOR UPDATE` でロックし、`201` で作成行 `{ subject, subject_type: "character", name, term, kind: "full_name", field: "detail", judgement: "approved", judged_at, added_manually: true }` を返す。重複または完了済み商品は `409`。
- `DELETE /api/v1/admin/products/{product_id}/characters/{character_id}`: `204/400/401/404/409`。`products` 行を `FOR UPDATE` でロックし、未完了商品の手動追加行 (`added_manually = true`) のみを削除して `204` を返す。商品または対象行が存在しない場合は `404`、自動候補 (`added_manually = false`) または完了済み商品は `409`。
- `POST /api/v1/admin/products/{product_id}/complete`: `204/400/401/404/409/415`。`Content-Type: application/json`（パラメータ許容）必須、body は 0 バイト（または ASCII 空白除去後空）または余剰フィールドなしの `{}`（`deny_unknown_fields`）のみ受理し、それ以外は `400`。`products` 行を `FOR UPDATE` でロックする。既に `product_reviews.status = 'completed'` なら `completed_at` / `completed_by` を変えず即座に `204`。未完了時は `product_characters` と `product_groups` のいずれかに `judgement IS NULL` 行があれば `409`、なければ UPSERT で `completed` にし `204`。
- `GET /api/v1/admin/evaluation/summary`: `200/400/401`（未知クエリ指定時は `400`）。単一の `REPEATABLE READ READ ONLY` トランザクションで集計し、`{ completed_total, by_bucket: { popular, few_shot, exclude_from_training, no_work }, works: [{ work_id, work_name, product_count, completed_count, bucket, bucket_source }] }` を返す。`by_bucket` は確認完了商品数の内訳、`works` は `product_count > 0` または `evaluation_buckets` に手動上書きがある作品のみを `completed_count DESC, product_count DESC, work_id ASC` で返し、バケット解決は `resolve_work_bucket` を共用する。
- `GET /api/v1/admin/evaluation/records?cursor&limit&bucket`: `200/400/401`。単一の `REPEATABLE READ READ ONLY` トランザクションで読み込み、`cursor`（前回最後の `product_id` UUID）、`limit` (`1..=500`, 既定 100)、`bucket`（任意: `popular`|`few_shot`|`exclude_from_training`|`no_work`）を受ける。`product_id ASC` で `limit + 1` 先読みにより `{ items: [{ product_id, name, detail_text, work_id, work_name, bucket, bucket_source, completed_at, completed_by, approved_character_ids, rejected_character_ids, approved_group_ids, rejected_group_ids, manually_added_character_ids }], next_cursor }` を返す（後続がなければ `next_cursor = null`）。各 `*_ids` 配列は UUID 昇順で、`approved_character_ids` は `manually_added_character_ids` を包含し、`judgement IS NULL` の行は含めない。
- `PUT /api/v1/admin/evaluation/buckets/{work_id}`: `204/400/401/404/415`。`Content-Type: application/json`（パラメータ許容）必須、body `{"bucket":"popular"|"few_shot"|"exclude_from_training"}`（`deny_unknown_fields`）。`updated_by` に `ADMIN_BASIC_USER` を記録して UPSERT する。
- `DELETE /api/v1/admin/evaluation/buckets/{work_id}`: `204/400/401/404`。手動上書きを削除して自動決定へ戻す。未知 `work_id` は `404`、既存作品なら未登録でも冪等に `204`。

**一致語強調レンジ**:
`highlights` の各要素 `{ field, start, end, term }` では、`field = "product_name"` が JSON の `name` 文字列、`field = "detail"` が JSON の `detail_text` 文字列を指し、`start`, `end` はそれぞれ対象文字列の UTF-16 コード単位インデックスによる半開区間 `[start, end)` とする。各候補は自身の `field` に対応するテキストのみを検索対象とし（他フィールドは対象外）、返却要素の `term` は候補の登録語（元の `term`）とする。`added_manually = false` の候補について、候補 `term` と対象文字列の双方へ同一の正規化（NFKC 正規化・ASCII 大文字小文字無視・Unicode 空白 `char::is_whitespace` 除去）を適用し、対象文字列側は各元文字の UTF-16 区間 `[utf16_start, utf16_end)` を保持する。正規化後 `term` が非空かつ対象文字列が存在する場合（`field = "detail"` かつ `detail_text = null` の場合は生成しない）に左から貪欲・非重複で全出現箇所を検索し、一致先頭文字の元 `utf16_start` 〜 末尾文字の元 `utf16_end`（NFKC で 1 文字が複数文字へ展開された文字に境界がかかった場合も元文字全体を含む区間）へ逆写像したうえで、同一 `(field, start, end, term)` を重複排除して `(field, start, end, term)` 昇順で返す。

**データモデル**:
- 新規 `product_reviews`: `product_id uuid PRIMARY KEY REFERENCES products (id)`, `status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'completed'))`, `completed_at timestamptz`, `completed_by text CHECK (completed_by IS NULL OR completed_by <> '')`, `updated_at timestamptz NOT NULL DEFAULT now()`, `CHECK ((status = 'completed' AND completed_at IS NOT NULL AND completed_by IS NOT NULL) OR (status = 'pending' AND completed_at IS NULL AND completed_by IS NULL))`。未登録商品は `pending` として扱う。
- 新規 `evaluation_buckets`: `work_id uuid PRIMARY KEY REFERENCES works (id)`, `bucket text NOT NULL CHECK (bucket IN ('popular', 'few_shot', 'exclude_from_training'))`, `updated_by text NOT NULL CHECK (updated_by <> '')`, `updated_at timestamptz NOT NULL DEFAULT now()`。手動上書きされた作品のみ保持する。
- 既存 `product_characters` 拡張: `added_manually boolean NOT NULL DEFAULT false` と `CHECK (NOT added_manually OR (judgement IS NOT NULL AND judgement = 'approved'))` を追加し、既存 `candidate_store::save` とは後方互換を保つ。

**作品バケット条件（案A: 自動決定＋手動上書き優先）**:
作品 `work_id` のバケットは次の優先順で解決する。
1. `evaluation_buckets` に手動上書き行があればその値（`bucket_source="manual"`）。
2. なければ自動決定（`bucket_source="auto"`）: `work_id` の 16 バイト表現（RFC 9562 ビッグエンディアン、`Uuid::as_bytes()`）に対する FNV-1a 64bit（`offset_basis = 0xcbf29ce484222325`, `prime = 0x100000001b3`）の `% 100 < 20` なら `exclude_from_training`、それ以外でその作品の総商品数 (`products` 件数、未収録時は 0 扱い) が `>= 20` なら `popular`、未満なら `few_shot`。
3. 商品の `work_id` が `NULL` なら `bucket=null`, `bucket_source=null`（クエリフィルタとサマリーでは `no_work`）。
解決とカーソルページングは検証済み Rust 関数 `resolve_work_bucket` / `select_evaluation_records_page` で一貫して実行し、自動決定は手動上書きを上書きしない。

**`unauthorized_request_returns_401_without_forwarding`**:
BASIC-1 の spec 関数。要求の Basic 資格情報が `auth` と一致しないなら、応答が `401 Unauthorized`（`WWW-Authenticate` 付き）であり、かつ後続ハンドラー `next` へ転送されていない（確認用データの読み書きが行われない）ことを表す。

**`authorized_request_is_forwarded`**:
BASIC-1 の対になる spec 関数。要求の Basic 資格情報が `auth` と一致するなら、応答が後続ハンドラー `next` へ転送した結果であることを表す。

**`basic_credentials_match`**:
要求の `Authorization` ヘッダーが `Basic <base64>` 形式（スキームは ASCII 大文字小文字無視）で、`split_once(':')` したユーザー名・パスワードが `AdminBasicAuth` と一致することを表す spec 関数。

**`response_was_forwarded`**:
応答が `forward_authenticated_admin_request` を通じて後続ハンドラーから生成されたことを表す spec 関数。

**`resolved_bucket_matches_manual_override_or_auto_rule`**:
`resolve_work_bucket` の spec 関数。`work_id` が `None` なら `bucket = None, source = None`、`manual_buckets` に一致があればその値と `Manual`、なければ FNV-1a 64bit と `work_counts`（未収録時 0）に基づく自動分類と `Auto` を返すことを表す。

**`products_are_sorted_and_unique_by_id`**:
入力の確認対象商品列が `product_id` の厳密昇順（重複なし）であることを表す spec 関数。

**`manual_buckets_are_unique_by_work_id`**:
入力の手動バケット上書き列が `work_id` ごとに重複しないことを表す spec 関数。

**`work_counts_are_unique_by_work_id`**:
入力の作品別商品数列が `work_id` ごとに重複しないことを表す spec 関数。

**`evaluation_limit_is_in_range`**:
評価レコード取得の `limit` が `1 <= limit <= 500` であることを表す spec 関数。

**`evaluation_page_contains_only_completed_matching_products_in_order`**:
REVIEW-1 の spec 関数。返却ページが「`status == Completed` かつ解決済みバケット（手動優先・自動決定）がフィルタ条件に一致し、`cursor` より大きい `product_id` を持つ商品集合の先頭最大 `limit` 件」と `product_id` 昇順・重複なしで一致し、`next_cursor` も後続要素の有無と一致することを表す。

**`evaluation_handler_returns_400_500_or_verified_200_page`**:
`get_evaluation_records` ハンドラーの spec 関数。`query` が不正なら `400` (`application/problem+json`)、DB 読込失敗なら `500`、成功なら `state` の DB スナップショットに対して `select_evaluation_records_page` が計算した REVIEW-1 適合ページから組み立てた `200` 応答を返すことを表す。

**`no_stored_pair_is_listed_twice`**:
既存の保存済み候補行に同一 `(group, subject)` の重複がないことを表す spec 関数。

**`no_pair_is_listed_twice`**:
生成候補列に同一 `(group, subject)` の重複がないことを表す spec 関数。

**`judged_rows_are_left_alone`**:
CHAR-3 の spec 関数。既存 `crates/domain/src/candidate.rs` の定義を維持し、人手判定済み行および人手追加行が変更・削除計画に含まれないことを表す。

**マイグレーション**:
`migrations/20270101000000_admin_reviews.sql` を追加し、`product_reviews`・`evaluation_buckets` の作成、`product_characters.added_manually` 列と `CHECK` 制約の追加、索引の定義、既存商品への `product_reviews` (`pending`) 初期投入を行う。

**テスト方針**:
単体、API統合、Webコンポーネント、E2E、認証失敗時 DB 非アクセス、既存 CHAR-3 回帰に加え、`pdd_spot`/`pdd_refute`、仕様変異、コード変異、`spec-quality`、`trust` を実施する。

**証明方針**:
ADR 0001 に従い `requires`/`ensures` は名前付き spec 関数の呼び出しのみで構成し、`#[utoipa::path]` を付与するハンドラーにはルール 6 に従い `// TRUSTED:` コメントを付ける。`/api/v1/admin` の実ミドルウェア `require_admin_basic_auth` に BASIC-1 を直接付けて証明し（`forward_authenticated_admin_request` の `requires` で未認証転送を型・証明レベルで禁止）、`resolve_work_bucket`・`select_evaluation_records_page`・`get_evaluation_records` ハンドラー本体で REVIEW-1 を証明し、既存 `crates/domain/src/candidate.rs::plan_candidate_changes` / `crates/app/src/candidates.rs::generate_candidates` / `crates/app/src/candidate_store.rs::save` の CHAR-3 契約を維持する。

## Relationships

- BASIC-1 は `/api/v1/admin` の実ミドルウェア `require_admin_basic_auth` の契約と API 統合テストで検証する。
- CHAR-3 は既存 `plan_candidate_changes` (`crates/domain/src/candidate.rs`) / `generate_candidates` / `candidate_store::save` 契約と回帰テストを維持し、管理 API が自動再生成を呼ばず、人手追加行も保持されることを確認する。
- REVIEW-1（M3-4 ローカル不変条件）は `resolve_work_bucket`・`select_evaluation_records_page`・`get_evaluation_records` の契約、および統合テストで検証する。

## Flagged ambiguities

- なし。

## Trusted Computing Base

**Axum header parsing, middleware routing, and forwarding adapter** *(assumed)*:
`Authorization` / `Content-Type` ヘッダーのパース、`OpenApiRouter` へのミドルウェア適用順序（`require_admin_basic_auth` → `require_json_content_type`）、`forward_authenticated_admin_request` が `next.run(req)` を 1 回呼んでその応答を返すこと、およびレスポンス組み立てが HTTP 仕様どおりである。→ [the contract it is assumed to keep](https://github.com/blue-jam/rainbowshoes-v2/blob/c90862cc4a5dcd304033028301cd1407c09a1877/crates/app/src/http.rs#L37-L45)

**Base64 decoding, `split_once(':')`, and constant-time credential comparison** *(assumed)*:
ランタイム Basic 認証ヘッダーの検証結果（スキームは ASCII 大文字小文字無視）が spec 述語 `basic_credentials_match` と一致し、定数時間比較を行う。→ [the contract it is assumed to keep](https://github.com/blue-jam/rainbowshoes-v2/blob/c90862cc4a5dcd304033028301cd1407c09a1877/crates/app/src/admin_api.rs#L263-L321)

**SQLx/PostgreSQL execution** *(assumed)*:
SQL が指定トランザクション分離・`FOR UPDATE` 直列化・制約・UPSERT 条件で実行される。評価レコードの読込は、単一の `REPEATABLE READ READ ONLY` トランザクション内で確認完了商品（`product_id ASC`、重複なし）・作品商品数・手動バケット・候補判定 ID 集合（`judgement IS NOT NULL` のみ、UUID 昇順）を一貫したスナップショットとして読む。→ [the contract it is assumed to keep](https://github.com/blue-jam/rainbowshoes-v2/blob/c90862cc4a5dcd304033028301cd1407c09a1877/crates/app/src/admin_store.rs#L770)

**Evaluation summary SQL** *(assumed)*:
`GET /evaluation/summary` の集計は単一の `REPEATABLE READ READ ONLY` トランザクションで商品と作品の件数、手動バケットを読む。→ [the contract it is assumed to keep](https://github.com/blue-jam/rainbowshoes-v2/blob/c90862cc4a5dcd304033028301cd1407c09a1877/crates/app/src/admin_store.rs#L700)

**Evaluation records query and response adapters** *(assumed)*:
クエリ解析が `cursor`、`limit`、`bucket` の入力契約を実装し、応答の組み立てが証明済みのページとスナップショットのメタデータを 200 JSON に変換する。統合テストで無効クエリの拒否とページの内容を照合する。→ [the contract it is assumed to keep](https://github.com/blue-jam/rainbowshoes-v2/blob/c90862cc4a5dcd304033028301cd1407c09a1877/crates/app/src/admin.rs#L260-L341)

**Utoipa generation** *(assumed)*:
ルート定義から OpenAPI を整合して生成する。→ [the contract it is assumed to keep](https://github.com/blue-jam/rainbowshoes-v2/blob/c90862cc4a5dcd304033028301cd1407c09a1877/crates/app/src/http.rs#L59-L68)

**Web (Next.js) Basic Auth, startup validation, and Origin validation** *(assumed)*:
Verus 検証対象外の TypeScript 実装であり、`instrumentation.ts` 起動時検証・`/admin` ミドルウェアの Basic 認証と `503` フェイルクローズ・`/admin/api/**` の `Origin` (`ADMIN_ALLOWED_ORIGIN`) 検証は Vitest と Playwright 統合テストで担保する。→ [the contract it is assumed to keep](https://github.com/blue-jam/rainbowshoes-v2/blob/c90862cc4a5dcd304033028301cd1407c09a1877/apps/web/instrumentation.ts#L1-L9)

</details>
