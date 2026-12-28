# M0: 死活監視の仕様

状態: **承認済み**(2026-12-29)

M0 は機能がないので、証明するのは死活監視だけです。仕様の書き方を確認するための見本も兼ねます。

## 保証すること

| ID | 保証すること | spec 関数 | 守る関数 |
| --- | --- | --- | --- |
| HEALTH-1 | データベースが応答するときは必ず「準備完了」、応答しないときは必ず「準備未完了」 | `ready_exactly_when_the_database_is_up` | `readiness`([health.rs](../crates/domain/src/health.rs)) |
| HEALTH-2 | 準備完了なら 200、準備未完了なら 503 を返す | `answers_200_when_ready_and_503_when_not` | `status_for`([health.rs](../crates/app/src/health.rs)) |
| HEALTH-3 | `/api/readyz` は 200 か 503 だけを返す | `answers_only_200_or_503` | `readyz` |
| (HEALTH-2 の一部) | `/api/healthz` は、データベースの状態に関係なく 200 を返す | `is_200_ok` | `healthz` |

## 証明せずに信頼すること

| 前提 | 確認方法 |
| --- | --- |
| `ping` が真を返すのは、PostgreSQL が問い合わせに応答したときだけ | `crates/app/tests/health.rs` |
| 接続プール `Db` の中身には何も仮定しない | なし |
| `StatusCode::OK` と `SERVICE_UNAVAILABLE` は、それぞれの定数そのもの(数値は仮定しない) | `crates/app/tests/health.rs` |
| utoipa のマクロが作る OpenAPI 用の型は、検証済みのコードから使わない | 生成物の差分検査 |

`readyz` が「`ping` の結果どおりに」200 と 503 を使い分けることは、仕様には書いていません。結合テストで確認します。
