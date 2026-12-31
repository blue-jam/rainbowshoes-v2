# Coolify へのデプロイ手順

公開先は `https://rainbowshoes.moe`(staging はありません)。イメージは GitHub Actions が作って GHCR に置き、サーバーではビルドしません。

## 0. 前提

`main` への push で CI がすべて成功し、次の3つのイメージが GHCR にあること。

- `ghcr.io/blue-jam/rainbowshoes-v2-api`
- `ghcr.io/blue-jam/rainbowshoes-v2-web`
- `ghcr.io/blue-jam/rainbowshoes-v2-opensearch`
- `ghcr.io/blue-jam/rainbowshoes-v2-backup`

## 1. サーバーの準備(一度だけ)

サーバーにログインして実行します。OpenSearch の起動に必要です。

```bash
echo 'vm.max_map_count=262144' | sudo tee /etc/sysctl.d/99-opensearch.conf
sudo sysctl --system
sysctl vm.max_map_count   # 262144 以上ならよい
free -h                   # available が 4GiB 以上あることを確認(ほかのアプリと共用)
```

## 2. DNS(star-domain)

1. `rainbowshoes.moe` の今の CNAME レコード(旧サーバー宛て)を削除する。
2. `rainbowshoes.moe` の A レコードを `160.251.174.111` で追加する。AAAA は追加しない。
3. `dig +short rainbowshoes.moe` が `160.251.174.111` だけを返すまで待つ(TTL は1時間)。

証明書は Coolify のプロキシが Let's Encrypt から自動で取得します。80 番と 443 番が外から届く必要があります。

## 3. Coolify でリソースを作る

1. プロジェクトと環境を選び、**+ New** → **Public Repository** で `https://github.com/blue-jam/rainbowshoes-v2` を指定する。
2. **General → Build pipeline** の **Build strategy** を **Compose** にする。
3. **Base Directory** は `/`、**Docker Compose Location** は `/deploy/compose.yaml`。
   この指定を忘れると、リポジトリ直下の開発用 `compose.yaml` が読まれ、本番のサービスは起動しません。
4. 環境変数 `POSTGRES_PASSWORD` を設定する。値は `openssl rand -hex 32` で作る(接続 URL に入るので、英数字だけにする)。
5. 環境変数 `B2_KEY_ID`、`B2_APPLICATION_KEY`、`B2_BUCKET` を設定する。バックアップはこの3つがないと起動しない。
6. **Domains → Add domain** で次の2つを追加する。

   | Service | 指定する URL |
   | --- | --- |
   | web | `https://rainbowshoes.moe:3000` |
   | api | `https://rainbowshoes.moe:8080/api` |

   `:3000` と `:8080` はコンテナ側のポートで、利用者は通常の 443 番でアクセスします。`postgres`、`opensearch`、`worker` にはドメインを付けません。
7. **Advanced → Proxy → Path prefixes** を **Keep paths as-is** にする。API は `/api` を含むパスを受け付けるので、削られると 404 になります。
8. **Deploy** を押す。

## 4. 確認

```bash
curl -i https://rainbowshoes.moe/            # 200、「準備中です。」
curl -i https://rainbowshoes.moe/api/healthz # 200
curl -i https://rainbowshoes.moe/api/readyz  # 200(503 ならデータベースに接続できていない)
```

Coolify の画面で、6つのサービスがすべて healthy であることも確認します。

## クロール

本番の worker は AMNIBUS を巡回します(`CRAWL_AMNIBUS=on`)。新着の一覧は1時間ごと、商品の詳細ページは文章を保存できるまで、作品ごとの一覧は1作品を1日1回までです。この順に選び、取得の間隔は30秒以上、1日 1,000 回までです。

サイトが 403、429、確認画面を返すと巡回を止め、エラーログに `Stopping the crawl of the shop` を出します。理由を確かめてから、worker コンテナで次を実行して再開します。

```bash
worker resume-crawl
```

理由と実行の記録は、テーブル `crawl_sites` の `stopped_reason` と `crawl_runs` にあります。詳細ページの実行は、`crawl_runs` の `product_id` にサイトの商品 ID が入ります。

詳細ページは、失敗すると翌日以降にもう一度読みます。5回読めなかった商品は諦めます。原因を直した後で、worker コンテナで次を実行すると、もう一度読みます。

```bash
worker retry-details
```

説明の欄の読み方は、1商品のページだけを見て決めています。詳細ページの取得を始めたら、最初の数十件の `offers.detail_text` を人が確かめます。

## 候補生成

worker は10分ごとに、商品名、本文、作品、マスタ、規則の版のどれかが変わった商品を探し、キャラクターと団体の候補を作ります([計画](../plans/m3-candidates.md))。候補は、まだ画面にも通知にも使いません。すぐ実行するには、worker コンテナで次を実行します。

```bash
worker generate-candidates
```

結果を確かめる SQL です。`postgres` のコンテナで `psql -U rainbowshoes -d rainbowshoes` を開いて実行します。

```sql
-- 商品ごとの候補数の分布(0件も数える)
SELECT found, count(*) FROM candidate_runs GROUP BY found ORDER BY found;
-- 多く一致した語
SELECT term, kind, count(DISTINCT product_id) AS products
FROM product_characters GROUP BY term, kind ORDER BY products DESC LIMIT 30;
```

## 更新と切り戻し

- 更新: CI の成功後に、Coolify で **Deploy** を押す。
  取り込みの実行中にデプロイすると中断し、worker が自動でやり直すのは24時間後です(ダンプを何度も受信しないため)。すぐやり直すには、worker コンテナで `worker import-masters` を実行します。
- 切り戻し: 環境変数 `IMAGE_TAG` に、戻したいコミットの完全な SHA を設定して **Deploy** を押す。
