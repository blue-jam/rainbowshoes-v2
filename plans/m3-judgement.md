# M3: キャラクター判定の全体

Status: 全体の順番と PLAN の変更は承認済み(2026-12-30)。段階ごとの詳しい仕様は、その段階で承認を取る

商品ごとに、写っている、または対象のキャラクターを自動で付けます。最初に作るのは [候補生成](m3-candidates.md) です。調査の根拠は [research/m3-candidates.md](../research/m3-candidates.md) にあります。候補生成は実装と証明が済み、残りは計画だけです。

```mermaid
flowchart LR
  m["マスタ<br>Wikidata・Wikipedia"] --> w
  p["商品名と詳細の文章"] --> w["作品を決める"]
  w --> c["候補生成(規則)"]
  c --> s["文章モデルで採点"]
  s --> a["自動採用"]
  s --> q["確認待ち"] --> h["確認画面で人が判定"]
  s --> r["不採用"]
  p -.未登録の名前.-> x["名前の抽出と登録"] -.-> m
```

## Decisions

| 決定 | 内容 |
| --- | --- |
| VTuber の作品 | 対象にする(2026-12-30) |
| VTuber の名前 | 日本語版 Wikipedia からも取る。記事がない事務所と個人は、商品ページからの自動登録で扱う。**Answer:** [2026-12-30](pdd-chat:pk137456d6?at=2026-12-30T13%3A03%3A21.445Z&claude=ce04ef39-9542-4e89-b5d3-eaadb3786ffb) |
| 作品が分からない商品 | フルネームの一致でも自動採用しない。**Answer:** 同上 |
| 確認画面の保護 | ログインができる M5 まで Basic 認証(2026-12-30) |
| 日次ダンプ | 評価データの確認を始める前に入れる(2026-12-30) |
| CAND-1〜6、BASIC-1 | PLAN 4章の大枠に足す。**Answer:** [2026-12-30](pdd-chat:pkb467b3a3?at=2026-12-30T13%3A28%3A50.053Z&claude=ce04ef39-9542-4e89-b5d3-eaadb3786ffb) |
| 順番と PLAN の変更 | 下の順番で進める。**Answer:** [2026-12-30](pdd-chat:pk0a3d9922?at=2026-12-30T13%3A31%3A29.478Z&claude=ce04ef39-9542-4e89-b5d3-eaadb3786ffb) |
| ダンプの保存先 | Backblaze B2。**Answer:** [2026-12-30](pdd-chat:pk137456d6?at=2026-12-30T13%3A03%3A21.445Z&claude=ce04ef39-9542-4e89-b5d3-eaadb3786ffb) |

## 分け方と順番

段階ごとに PR を分けます。仕様の承認は、証明がある段階ごとに取ります。

| 段階 | 内容 | 終わりの条件 | 証明 |
| --- | --- | --- | --- |
| 3-1 | [候補生成](m3-candidates.md)。登録済みの名前だけを使う | 本番の商品に候補が保存される。1商品あたりの件数と、多く一致した語を確認した | CAND-1〜6 |
| 3-2 | VTuber 事務所の取り込み | Varium の商品に作品が付き、タレントが候補に出る | なし(取り込みのアダプタ。テストで確かめる) |
| 3-3 | 日次ダンプ | B2 にダンプがあり、復元を一度実行した | なし(テストと手順で確かめる) |
| 3-4 | 確認画面(Basic 認証)と評価データ | 評価データ300商品を確認した | BASIC-1、CHAR-3 |
| 3-5 | 未登録の名前の抽出と登録 | 未登録の作品の商品に、作品とキャラクターが登録される | 登録の規則(裏付けがない名前は未確定) |
| 3-6 | 文章モデル(学習データ、学習、ONNX、推論) | 公開の条件(PLAN 6章)を開発機で満たす | CHAR-1、2、4、5、6 |
| 3-7 | VPS で処理時間とメモリを実測し、本番に入れる | 実測を記録し、公開の条件を本番の版で確かめた | なし |

順番の理由:

- **3-2 を早くする。** 本番の商品56件はすべて Varium なので、これがないと本番で候補が1件も出ません。
- **3-3 は 3-4 より先。** 人が確認した結果は作り直せないためです。ほかの段階とは独立なので、前倒しもできます。
- **3-5 は 3-4 より後。** 抽出モデルの良し悪しにも評価データを使います。PLAN 9章の並び(抽出が先)からは変わります。

評価データは、人気作、少数の作品、学習に含めない作品を分けて選びます。今は Varium しかないので、クロールで商品がたまるまで300件はそろいません。3-4 の画面を作った時点で、作品の偏りを確かめます。

## 3-2: VTuber 事務所の取り込み

| 項目 | 内容 |
| --- | --- |
| 作品 | Wikidata の「VTuber事務所」(Q126480223)で、日本語の名前がある項目 |
| キャラクター | 事務所の記事の「所属タレント」などの節。過去の所属も含める(商品が残るため) |
| 除くもの | 「運営スタッフ」の節(今の除外語「スタッフ」で除ける) |
| 作品の付け方 | 変えない。Varium は Wikidata の名前が AMNIBUS の作品名と一致するので、次に一覧を読んだとき(1日以内)に付く |

この段階の最初に、記事がある18件の見出しを調べて、読む節の名前を決めます。Varium 以外は未確認です。M1 の計画の「作品の対象」に VTuber 事務所を足します。

## 3-3: 日次ダンプ

| 項目 | 内容 |
| --- | --- |
| 仕組み | `deploy/compose.yaml` に `backup` サービスを足す。`pg_dump -Fc` を毎日 4:00(日本時間)に実行し、rclone で B2 へ送る |
| 保存の期間 | 30日。B2 のライフサイクル規則で消す |
| 上限 | メモリ 256MiB |
| 監視 | 最後に成功してから26時間を過ぎると unhealthy。成否は必ずログに出す |
| 暗号化 | 今は個人情報がないので、しない。**M5 の前に入れる**(利用者の情報が入るため) |

Coolify のバックアップ機能は使いません。Git から Compose で配置したアプリの DB に使えるかが、公式の文書に書かれていないためです。

### あなたがする操作(3-3)

PR をマージする前に:

1. Backblaze で非公開のバケットを作る。
2. バケットの **Lifecycle Settings** で独自の規則を足す。接頭辞は `daily/`、`daysFromUploadingToHiding` は 30、`daysFromHidingToDeleting` は 1。ダンプは毎日違う名前なので、「古い版を N 日残す」の設定では消えません。
3. **Application Keys** で、このバケットだけに使えるキーを作る。まず **Write Only** にする(VPS が乗っ取られても、読み出せないようにするため)。rclone がこの権限で送れるかは実装で確かめ、送れなければ Read and Write に変えます。
4. Coolify の環境変数に `B2_KEY_ID`、`B2_APPLICATION_KEY`、`B2_BUCKET` を設定する。設定がないとデプロイは失敗します。

デプロイの後に:

5. `backup` が healthy で、B2 に `daily/` のファイルがあることを確かめる。
6. 復元を一度実行する。B2 の画面から最新のダンプを取得して VPS に置き、次を実行する。

```bash
docker run -d --name restore-check -e POSTGRES_PASSWORD=check \
  postgres:18@sha256:6ffe8a1f493d046f17c6ba72238347d9b9c63bf90d1dd385ecee394942eaf8bc
until docker exec restore-check pg_isready -h 127.0.0.1 -U postgres; do sleep 2; done
docker exec -i restore-check pg_restore -U postgres -d postgres --no-owner --exit-on-error < 最新.dump
docker exec restore-check psql -U postgres -c \
  "SELECT (SELECT count(*) FROM works) AS works, (SELECT count(*) FROM products) AS products"
docker rm -f -v restore-check
```

件数が本番と合えば完了です。

## 3-4: 確認画面と評価データ

### 画面でできること

- 商品名と文章(一致した語を強調)と、候補を表示する。
- 候補を承認か却下する。
- **候補にないキャラクターを検索して足す。** これがないと、取りこぼし(再現率)を測れません。
- 商品を「確認完了」にする。完了した商品だけを評価に使う。

### Basic 認証

```mermaid
flowchart LR
  b["ブラウザ"] -->|"/admin(Basic)"| w["web"]
  w -->|"同じ Authorization を渡す(内部網)"| a["api /api/v1/admin"]
  b -.->|"直接呼んでも同じ確認"| a
```

| 項目 | 内容 |
| --- | --- |
| 確認する場所 | web(`/admin` 以下)と api(`/api/v1/admin` 以下)の両方。api は公開の URL から直接呼べるため |
| 資格情報 | 環境変数 `ADMIN_BASIC_USER`、`ADMIN_BASIC_PASSWORD`(20文字以上)。短いか空なら起動しない |
| 別サイトからの書き込み | ブラウザは Basic の資格情報を自動で送る。書き込みは `Content-Type: application/json` だけを受け付け、web は `Origin` を確かめる |
| 保証(BASIC-1) | 資格情報が一致しないリクエストは、確認用のデータを読み書きせず 401 を返す。api の入口を証明する。web 側はテスト |
| 保証しないこと | 総当たりの回数制限はしない。長いパスワードで防ぐ。失敗はログに出す |
| M5 で | Firebase のログインと AUTH-3 に置き換え、Basic 認証を削除する |

プロキシ(Coolify)の Basic 認証ではなくアプリで確認するのは、CI でテストと証明ができ、デプロイの設定に依存しないためです。

### あなたがする操作(3-4)

PR をマージする前に:

1. パスワードを `openssl rand -hex 24` で作る。
2. Coolify の環境変数に `ADMIN_BASIC_USER` と `ADMIN_BASIC_PASSWORD` を設定する。

デプロイの後に:

```bash
curl -i https://rainbowshoes.moe/admin                      # 401
curl -i https://rainbowshoes.moe/api/v1/admin/products      # 401
curl -i -u "ユーザー名" https://rainbowshoes.moe/admin      # パスワードを聞かれ、200
```

## 3-5〜3-7

詳しい仕様は、その段階の前に書いて承認を取ります。今決まっているのは PLAN 6章の内容と、次の2点です。

- 3-5 では、商品ごとにサイトの作品分類を保存する列を足す。今は商品に残らないので、未登録の作品名が分かりません。
- 3-6 の評価では、作品が分かる商品と分からない商品を分けて数える。

## PLAN.md への反映

承認を受けて、[PLAN.md](../docs/PLAN.md) の1、4、5、6、7、9章に反映しました。

## 本番で確かめてほしいこと

Coolify の `postgres` のターミナルで `psql -U rainbowshoes -d rainbowshoes` を開いて実行し、結果をください。3-1 の実装の前に使います。

```sql
-- 商品がすべて Varium か
SELECT title_ids, title FROM site_works ORDER BY title;
SELECT count(*) AS products, count(work_id) AS with_work,
       count(o.detail_text) AS with_text
FROM products p JOIN offers o ON o.product_id = p.id;
-- マスタの大きさと、短い名前の数(誤一致の見積もり)
SELECT count(*) AS characters,
       count(*) FILTER (WHERE char_length(normalized_name) <= 2) AS two_chars_or_less
FROM characters;
SELECT count(*) FROM character_aliases;
SELECT count(*) FROM character_groups;
-- 名前の書かれ方の確認
SELECT name FROM products ORDER BY created_at, id LIMIT 60;
```
