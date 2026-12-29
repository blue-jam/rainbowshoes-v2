# M1: マスタの取り込みとスキーマ

状態: **承認済み**(2026-12-29、[回答](pdd-chat:pkce56f90b?at=2026-12-29T00%3A29%3A50.670Z&claude=4ccc6628-6719-4fac-a232-6971c1205cc9))。調査の根拠: [research/m1-sources.md](../research/m1-sources.md)

## 決まったこと

[回答(2026-12-29)](pdd-chat:pk87a16b81?at=2026-12-28T23%3A52%3A18.551Z&claude=4ccc6628-6719-4fac-a232-6971c1205cc9)

| 項目 | 決定 |
| --- | --- |
| 作品 | Wikidata のアニメとゲームの項目から取る |
| キャラクター、読み、団体 | 基本は日本語版 Wikipedia。Wikidata で補う |
| 新しい作品とキャラクター | 自動で追加する |
| 推し登録と新着通知 | キャラクターに加えて、作品と団体も対象にする |
| User-Agent の連絡先 | `https://github.com/blue-jam/rainbowshoes-v2` |

## こちらで決めたこと(変えられます)

| 項目 | 決定 | 理由 |
| --- | --- | --- |
| 自動追加の方法 | worker が週1回、取り込み直す。手元では `worker import-masters` で1回実行する | 商品ページからの追加(M3)の前でも、新作が入る |
| 団体の見出し | 「その他の登場人物」などは除外語で落とす | 漏れは M7 の管理画面で消す |
| 名前や主な作品の変更 | キャラクターと団体の名前か主な作品が変わると、別の行が増える。古い行は残す | 削除しないことを優先する。統合は M7 |
| 同じ作品の同姓同名 | 1件にまとまる | まれ |
| 複数の作品に出るキャラクター | 1件に「主な作品」を1つ決め、ほかは `character_works` でつなぐ(下の表)。**別々の記事に載るキャラクターは、別の行になる**(統合は M7) | 同じ名前だけでは同じ人物と判断できない |
| 出典が重なるとき | 先に並ぶ出典(Wikipedia)の名前を使う。読みなどの空欄は、後の出典で埋める | 指示のとおり Wikipedia を基本にする |
| im@sparql | M1 では使わない | 指示のとおり |
| データのコミット | しない。`data/` は作らない | Wikipedia は CC BY-SA |

主な作品の決め方(候補は、`works` に行ができる作品だけ。漫画や小説の項目は選ばない):

| 項目の出典 | 主な作品 |
| --- | --- |
| Wikipedia | 記事の作品 |
| Wikidata(正規化した名前が同じ Wikipedia の項目があり、その主な作品が P1441 の候補にある) | その作品。複数あれば ID が最小のもの |
| Wikidata(上以外) | 日本語版の記事がある候補のうち ID が最小のもの。なければ、候補のうち ID が最小のもの |

出典の内容が変わらなければ、繰り返し取り込んでも同じ作品になります。

## 保証すること

「キー」は、同じ項目かを決める値です。作品は Wikidata の ID です。キャラクターと団体は「主な作品の ID + 正規化した名前」です。表示する名前はキーと別に持つので、作品の題が変わっても同じ行を更新します。

以下は、作品、キャラクター、団体の行についての保証です。`plan_changes` は [master.rs](../crates/domain/src/master.rs)、`import_masters` と `save_changes` は [import.rs](../crates/app/src/import.rs) にあります。

| ID | 保証すること | spec 関数 | 守る関数 |
| --- | --- | --- | --- |
| IMPORT-1 | 戻り値は実行した操作と一致する。保存を呼ぶのは、取得と読み込みが成功したときに1回だけ。「成功」はコミットできたときだけ返す | `the_outcome_reports_the_steps_that_ran` | `import_masters` |
| IMPORT-2 | 同じキーの行があれば更新し、ないときだけ追加する | `existing_rows_are_updated_and_only_new_keys_are_inserted` | `plan_changes` |
| IMPORT-4 | 書き込むのは、名前が 1〜200 文字で、ID が空でなく、所属先の作品がある項目だけ | `only_writable_items_are_written` | 同上 |
| (取りこぼしなし) | 登録できる項目のキーは、すべて書き込む | `every_writable_key_is_written` | 同上 |
| IMPORT-5 | 同じキーへの書き込みは1回だけ | `each_key_is_written_at_most_once` | 同上 |
| IMPORT-6 | 同じキーの項目が複数あるときは、登録できる項目のうち、先に並ぶものを書き込む | `the_first_writable_item_of_a_key_is_written` | 同上 |
| (所属先) | 保存後に行がある作品の ID を、過不足なく返す | `lists_exactly_the_works_after_saving` | `work_ids` |
| (所属先) | 作品の所属先は、空のスコープだけ | `is_the_root_scope_alone` | `root_scope` |
| (前提) | 渡す行のキーは重ならない(`requires`) | `no_two_rows_share_a_key` | `plan_changes` の呼び出し側 |
| (保存の条件) | 3種類とも上の規則に従う変更だけを保存できる(`requires`)。読み込んだ行と取得した項目に対して確かめる | `every_kind_follows_the_import_rules` | `save_changes` の呼び出し側 |
| IMPORT-3 | 削除しない | 3種類の行は型で表現(`Change` は追加と更新だけ) | SQL は結合テスト |

## 証明せずに信頼すること

下の表の `ensures` が述べるのは、操作の記録、キーが重ならないこと、返す一覧が同じことだけです。Wikipedia を先に並べること、主な作品の選び方、トランザクションと排他、実際に書き込むことは、仕様に書かれていない前提で、テストで確かめます。

| 前提 | spec 関数(`ensures`) | 確認方法 |
| --- | --- | --- |
| `fetch_masters` は、すべての取得に成功したときだけ項目を返し、Wikipedia の項目を先に並べる。主な作品は、上の表の決まりで選ぶ | `the_fetch_was_recorded` | 代役のサーバーを使うテスト |
| `begin_import` は、1つのトランザクションを開き、ほかの取り込みを排他する。読んだ行のキーは重ならない | `the_load_was_recorded`、`rows_of_every_kind_have_distinct_keys` | 一意制約と結合テスト |
| `existing_keys` と `fetched_records` は、読んだ行と取得した項目をそのまま返す | `is_the_rows_of`、`is_the_records_of` | 結合テスト、fixture |
| `save_changes` は、渡された変更をそのトランザクションで書き、コミット後にだけ真を返す | `the_save_was_recorded` | 実物の PostgreSQL を使う結合テスト |

次は `save_changes` の中で行います。**証明の対象外**で、結合テストで確かめます。

| 内容 |
| --- |
| 別名(`work_nicknames`、`character_aliases`)、`character_works`、`group_members` は追加だけする |
| 何も削除しない |
| 新しい値が空のときは、今の値(読みなど)を残す |

worker の週1回の実行、`worker import-masters` コマンド、結果のログも**証明の対象外**です。テストで確かめます。失敗はログに出し、コマンドは 0 以外で終了します。

取得した内容から名前、読み、団体を正しく取り出すことと、名前の正規化(NFKC、空白の整理)も、自作の fixture と単体テストで確かめます。実データの正しさは保証しません。

## M1 で作るテーブル

| テーブル | 内容 | 計画書との違い |
| --- | --- | --- |
| `works` | 作品 | |
| `work_nicknames` | 作品の別名 | |
| `characters` | 名前、姓、名、読み | |
| `character_aliases` | 愛称、別表記 | **追加**(候補生成に必要) |
| `character_works` | キャラクターと作品(多対多) | **追加** |
| `character_groups` | 団体(ユニット、バンド、学校など)。作品に属する | 作品との関係を追加 |
| `group_members` | 団体のメンバー | |

- ID は UUIDv7。作品、キャラクター、団体は、キーに一意制約を付け、出典の URL を持ちます(画面の出典表示は M4)。`characters` と `character_groups` は、主な作品を `work_id` に持ちます。
- 商品、販売ページ、利用者、推し、通知は、使うマイルストーンで作ります。

## 計画書の直し(承認の後)

M1 の分:

| 場所 | 直す内容 |
| --- | --- |
| 3章 リポジトリ構成 | `data/` を削る |
| 4章 仕様の大枠 | IMPORT-1〜6 を加える |
| 5章 データ | `character_aliases`、`character_works` を加える。団体は作品に属する |
| 6章 全作品への対応 | 情報源を Wikidata と日本語版 Wikipedia にする。定期同期は週1回 |
| 9章 M1 の完了条件 | 「Wikidata と Wikipedia のマスタを投入できる」にする |

追加の要望(実装は後のマイルストーン。詳細な仕様はそのときに承認):

| 要望 | 反映の案 | 時期 |
| --- | --- | --- |
| 作品と団体でも検索する | 索引と検索条件に加える。判定で団体も関連付ける | M3、M4 |
| 推し登録と通知の対象を広げる | NOTIF-1 を「利用者の推し(キャラクター、作品、団体)に関連し…」に変える | M5、M6 |
| グッズの種類のタグ | 複数のタグ。通販サイトの分類から付け、なければ判定する。アパレル、文房具、アクセサリー、ライブグッズ、缶バッジ・キーホルダー、フィギュア・ぬいぐるみ、生活雑貨、CD・映像・書籍、その他 | M2〜M4 |
| デザインシステム | M4 の最初に色、文字、余白の決まりと共通部品を決め、すべての画面で使う | M4 |
