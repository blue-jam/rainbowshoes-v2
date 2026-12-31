//! `import_masters` against stand-in Wikidata and dump servers and a real PostgreSQL
//! (`docker compose up -d postgres`, DATABASE_URL). Every name here is invented.

// The trust gate verifies every test target of a crate that has `pdd_spot` tests.
#[allow(unused_imports)]
use vstd::prelude::*;

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use rainbowshoes_app::db::Db;
use rainbowshoes_app::import::{ImportOutcome, Importer, import_masters, run_import};
use rainbowshoes_app::masters::fetch::Sources;
use rainbowshoes_app::masters::store;
use rainbowshoes_app::schedule::{Due, due};
use serde_json::{Value, json};
use sqlx::PgPool;

/// What the stand-in servers answer. Tests change it between runs.
#[derive(Default)]
struct World {
    work_name: String,
    /// The wikitext of the manga's article.
    article: String,
    /// Adds one VTuber agency and its talents.
    agency: bool,
    /// The Wikidata reading of the second character.
    reading: Option<String>,
    dump_missing: bool,
    /// The dump ends before its closing tag.
    dump_cut: bool,
    /// The first connection of the dump drops halfway.
    drops_once: bool,
    /// The ranges the dump was asked for.
    ranges: Vec<String>,
    /// How many requests are still answered with 429.
    busy: u32,
    /// Adds a second work, a spin-off of the first, and character lists.
    lists: bool,
}

type Shared = Arc<Mutex<World>>;

const ARTICLE: &str = "== 登場人物 ==\n=== こもれび団 ===\n\
    ; {{読み仮名|青空 ひかり|あおぞら ひかり}}\n; 月野 しずく\n\
    == アニメ ==\n; 無関係\n";

fn item(id: &str) -> Value {
    json!({ "value": format!("http://www.wikidata.org/entity/{id}") })
}

fn text(value: &str) -> Value {
    json!({ "value": value })
}

async fn sparql(State(world): State<Shared>, Form(form): Form<Vec<(String, String)>>) -> Response {
    let mut world = world.lock().unwrap();
    if world.busy > 0 {
        world.busy -= 1;
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    let query = &form.iter().find(|(key, _)| key == "query").unwrap().1;
    let manga = query.contains("wdt:P31 wd:Q21198342");
    let anime = query.contains("wdt:P31 wd:Q63952888");
    let rows = if query.starts_with("SELECT ?w ?l ?article") && manga {
        let mut rows = vec![
            json!({ "w": item("Q1"), "l": text(&world.work_name), "article": text("星の漫画") }),
        ];
        if world.lists {
            let article = text("星の海 (漫画)");
            rows.push(json!({ "w": item("Q3"), "l": text("星の海"), "article": article }));
        }
        rows
    } else if query.starts_with("SELECT ?w ?s ") && manga && world.lists {
        vec![json!({ "w": item("Q3"), "s": item("Q1") })]
    } else if query.starts_with("SELECT ?w ?l ?article") && anime {
        vec![json!({ "w": item("Q2"), "l": text("星のアニメ") })]
    } else if query.starts_with("SELECT ?w ?a ") && manga {
        vec![json!({ "w": item("Q1"), "a": text("ほしまん") })]
    } else if query.starts_with("SELECT ?w ?s ") && anime {
        vec![json!({ "w": item("Q2"), "s": item("Q1") })]
    } else if query.starts_with("SELECT DISTINCT ?c ?l ?w") && anime {
        vec![
            json!({ "c": item("Q50"), "l": text("青空ひかり"), "w": item("Q2") }),
            json!({ "c": item("Q51"), "l": text("月野しずく"), "w": item("Q2") }),
            json!({ "c": item("Q52"), "l": text("雲居そら"), "w": item("Q2") }),
        ]
    } else if query.starts_with("SELECT DISTINCT ?c ?a ") && anime {
        vec![json!({ "c": item("Q50"), "a": text("ぴかりん") })]
    } else if query.starts_with("SELECT DISTINCT ?c ?r ") && anime {
        world
            .reading
            .iter()
            .map(|reading| json!({ "c": item("Q51"), "r": text(reading) }))
            .collect()
    } else if query.starts_with("SELECT ?w ?l ?article")
        && world.agency
        && query.contains("Q126480223")
    {
        vec![json!({
            "w": item("Q124305603"),
            "l": text("Varium -ぶいありうむっ！-"),
            "article": text("Varium")
        })]
    } else if query.starts_with("SELECT ?w ?a ") && world.agency && query.contains("Q126480223") {
        vec![json!({
            "w": item("Q124305603"),
            "a": text("ぶいありうむ")
        })]
    } else {
        Vec::new()
    };
    Json(json!({ "results": { "bindings": rows } })).into_response()
}

/// The manga's article as a bzip2 dump, served as dumps.wikimedia.org does.
async fn dump(State(world): State<Shared>, headers: HeaderMap) -> Response {
    let mut world = world.lock().unwrap();
    if world.dump_missing {
        return StatusCode::NOT_FOUND.into_response();
    }
    let page = |title: &str, text: &str| {
        let text = text.replace('&', "&amp;").replace('<', "&lt;");
        format!(
            "<page><title>{title}</title><ns>0</ns><revision><text>{text}</text></revision></page>"
        )
    };
    let redirect = |title: &str, target: &str| {
        format!(
            "<page><title>{title}</title><ns>0</ns><redirect title=\"{target}\" />\
             <revision><text>#REDIRECT</text></revision></page>"
        )
    };
    let mut pages = page("星の漫画", &world.article);
    if world.agency {
        pages += &page(
            "Varium",
            "== 所属タレント ==\n=== 一期生 ===\n\
             ; {{読み仮名|涼月すい|すずつきすい}}\n; 綿宮あひる\n\
             == 過去の所属タレント ==\n; 飴望にぃな\n\
             == 運営スタッフ ==\n; 運営の人",
        );
    }
    if world.lists {
        pages += &[
            redirect("星の海 (漫画)", "星の海 完全版"),
            page(
                "星の海 完全版",
                "== 登場人物 ==\n; 本編の人\n{{Main|星の海のキャラクター一覧}}\n",
            ),
            // Named after no work: only the link through the redirect says whose it is.
            redirect("星の海のキャラクター一覧", "船乗りの登場人物"),
            page("船乗りの登場人物", "== 主要 ==\n; 船乗り\n"),
            page("星の海の登場人物", "== 主要 ==\n; 一覧の人\n"),
            page("星の漫画の登場人物", "== 主要 ==\n; 孤立した一覧の人\n"),
            page("無関係の登場人物", "== 主要 ==\n; 無関係の人\n"),
        ]
        .concat();
    }
    let end = if world.dump_cut { "" } else { "</mediawiki>" };
    let xml = format!("<mediawiki>{pages}{end}");
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
    encoder.write_all(xml.as_bytes()).unwrap();
    let file = Bytes::from(encoder.finish().unwrap());

    let range = headers
        .get(header::RANGE)
        .map(|value| value.to_str().unwrap().to_owned());
    if let Some(range) = range {
        let from: usize = range["bytes=".len()..range.len() - 1].parse().unwrap();
        world.ranges.push(range);
        return (StatusCode::PARTIAL_CONTENT, file.slice(from..)).into_response();
    }
    let etag = [(header::ETAG, "\"one\"")];
    if std::mem::take(&mut world.drops_once) {
        // Promises the whole file, sends half and breaks the connection.
        let half: Result<Bytes, std::io::Error> = Ok(file.slice(..file.len() / 2));
        // The wait lets the half leave before the connection breaks.
        let broken = futures_util::stream::once(async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            Err(std::io::Error::other("dropped"))
        });
        let body = Body::from_stream(futures_util::stream::iter([half]).chain(broken));
        let length = [(header::CONTENT_LENGTH, file.len().to_string())];
        return (etag, length, body).into_response();
    }
    (etag, file).into_response()
}

async fn serve() -> (Shared, Sources) {
    let world: Shared = Arc::new(Mutex::new(World {
        work_name: "星の漫画".to_owned(),
        article: ARTICLE.to_owned(),
        reading: Some("つきの しずく".to_owned()),
        ..World::default()
    }));
    let app = Router::new()
        .route("/sparql", post(sparql))
        .route("/dump", get(dump))
        .with_state(world.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let sources = Sources {
        sparql: format!("{base}/sparql"),
        dump: format!("{base}/dump"),
    };
    (world, sources)
}

async fn run(pool: &PgPool, sources: &Sources) -> ImportOutcome {
    let db = Db::from_pool(pool.clone());
    let mut importer = Importer::new(db, sources.clone(), Duration::from_millis(1)).unwrap();
    import_masters(&mut importer).await
}

async fn strings(pool: &PgPool, query: &'static str) -> Vec<String> {
    sqlx::query_scalar(query).fetch_all(pool).await.unwrap()
}

async fn row_counts(pool: &PgPool) -> Vec<String> {
    strings(
        pool,
        "SELECT n::text FROM (VALUES
            (1, (SELECT count(*) FROM works)), (2, (SELECT count(*) FROM work_nicknames)),
            (3, (SELECT count(*) FROM characters)), (4, (SELECT count(*) FROM character_aliases)),
            (5, (SELECT count(*) FROM character_works)),
            (6, (SELECT count(*) FROM character_groups)),
            (7, (SELECT count(*) FROM group_members))) AS t(i, n) ORDER BY i",
    )
    .await
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_first_import_writes_every_table(pool: PgPool) {
    let (_, sources) = serve().await;

    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));

    // One work: the anime is folded into the manga, and its title is a nickname.
    assert_eq!(
        strings(&pool, "SELECT wikidata_id FROM works").await,
        ["Q1"]
    );
    assert_eq!(
        strings(
            &pool,
            "SELECT name FROM work_nicknames ORDER BY name COLLATE \"C\""
        )
        .await,
        ["ほしまん", "星のアニメ"]
    );
    // Wikipedia's spelling wins; Wikidata adds the alias and fills the missing reading.
    assert_eq!(
        strings(
            &pool,
            "SELECT concat_ws('/', name, family_name, given_name, reading, source_url LIKE
                 'https://ja.wikipedia.org/wiki/%')
             FROM characters ORDER BY name COLLATE \"C\""
        )
        .await,
        [
            "月野 しずく/つきの しずく/t",
            "雲居そら/f",
            "青空 ひかり/青空/ひかり/あおぞら ひかり/t"
        ]
    );
    assert_eq!(
        strings(&pool, "SELECT name FROM character_aliases").await,
        ["ぴかりん"]
    );
    assert_eq!(
        strings(&pool, "SELECT name FROM character_groups").await,
        ["こもれび団"]
    );
    assert_eq!(row_counts(&pool).await, ["1", "2", "3", "1", "3", "1", "2"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_vtuber_agency_writes_its_talents_and_past_talents(pool: PgPool) {
    let (world, sources) = serve().await;
    world.lock().unwrap().agency = true;

    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));

    assert_eq!(
        strings(&pool, "SELECT name FROM works ORDER BY name COLLATE \"C\"").await,
        ["Varium -ぶいありうむっ!-", "星の漫画"]
    );
    assert_eq!(
        strings(
            &pool,
            "SELECT c.name FROM characters c JOIN works w ON w.id = c.work_id \
             WHERE w.wikidata_id = 'Q124305603' ORDER BY c.name COLLATE \"C\""
        )
        .await,
        ["涼月すい", "綿宮あひる", "飴望にぃな"]
    );
    assert_eq!(
        strings(
            &pool,
            "SELECT n.name FROM work_nicknames n JOIN works w ON w.id = n.work_id \
             WHERE w.wikidata_id = 'Q124305603'"
        )
        .await,
        ["ぶいありうむ"]
    );
    assert!(
        strings(&pool, "SELECT name FROM characters")
            .await
            .iter()
            .all(|name| name != "運営の人")
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_later_import_updates_rows_and_deletes_nothing(pool: PgPool) {
    let (world, sources) = serve().await;
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));
    let ids = "SELECT id::text FROM works UNION ALL SELECT id::text FROM characters
               UNION ALL SELECT id::text FROM character_groups ORDER BY 1";
    let before = strings(&pool, ids).await;
    let counts = row_counts(&pool).await;

    {
        let mut world = world.lock().unwrap();
        world.work_name = "新しい題".to_owned();
        world.article =
            "== 登場人物 ==\n=== こもれび 団 ===\n; 青空　ひかり\n; 月野 しずく\n".to_owned();
        world.reading = None;
    }
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));

    assert_eq!(strings(&pool, ids).await, before);
    assert_eq!(strings(&pool, "SELECT name FROM works").await, ["新しい題"]);
    // The same group under a respelled heading is renamed, not added.
    assert_eq!(
        strings(&pool, "SELECT name FROM character_groups").await,
        ["こもれび 団"]
    );
    // Neither source gives these readings now: they stay.
    assert_eq!(
        strings(
            &pool,
            "SELECT reading FROM characters WHERE reading IS NOT NULL ORDER BY reading COLLATE \"C\""
        )
        .await,
        ["あおぞら ひかり", "つきの しずく"]
    );
    assert_eq!(row_counts(&pool).await, counts);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failed_fetch_writes_nothing(pool: PgPool) {
    let (world, sources) = serve().await;
    world.lock().unwrap().dump_missing = true;
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::FetchFailed
    ));
    assert_eq!(row_counts(&pool).await, ["0"; 7]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_dump_cut_short_writes_nothing(pool: PgPool) {
    let (world, sources) = serve().await;
    world.lock().unwrap().dump_cut = true;
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::FetchFailed
    ));
    assert_eq!(row_counts(&pool).await, ["0"; 7]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_dropped_dump_continues_where_it_stopped(pool: PgPool) {
    let (world, sources) = serve().await;
    world.lock().unwrap().drops_once = true;
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));
    assert_eq!(world.lock().unwrap().ranges.len(), 1);
    assert_eq!(row_counts(&pool).await, ["1", "2", "3", "1", "3", "1", "2"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_busy_server_is_asked_again(pool: PgPool) {
    let (world, sources) = serve().await;
    world.lock().unwrap().busy = 2;
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failed_write_rolls_everything_back(pool: PgPool) {
    let (_, sources) = serve().await;
    // Groups are written last, after works and characters.
    sqlx::raw_sql(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql
         AS $$ BEGIN RAISE 'refused'; END $$;
         CREATE TRIGGER refuse BEFORE INSERT ON character_groups
         FOR EACH ROW EXECUTE FUNCTION refuse()",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::SaveFailed
    ));
    assert_eq!(row_counts(&pool).await, ["0"; 7]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_missing_table_fails_the_load(pool: PgPool) {
    let (_, sources) = serve().await;
    sqlx::raw_sql("DROP TABLE group_members, product_groups, character_groups")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::LoadFailed
    ));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_second_import_waits_for_the_first(pool: PgPool) {
    let (_, sources) = serve().await;
    let first = store::begin(&pool).await.unwrap();
    let second = tokio::spawn({
        let pool = pool.clone();
        async move { run(&pool, &sources).await }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!second.is_finished());
    drop(first);
    assert!(matches!(second.await.unwrap(), ImportOutcome::Committed));
}

#[sqlx::test(migrations = "../../migrations")]
async fn character_lists_go_to_the_works_they_are_named_after(pool: PgPool) {
    let (world, sources) = serve().await;
    {
        let mut world = world.lock().unwrap();
        world.lists = true;
        // The first work links to the second's list too.
        world.article = format!("{ARTICLE}== 登場キャラクター ==\n{{{{Main|星の海の登場人物}}}}\n");
    }
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));
    assert_eq!(
        strings(
            &pool,
            "SELECT w.wikidata_id || '/' || c.name FROM characters c
             JOIN works w ON w.id = c.work_id
             WHERE c.source_url LIKE 'https://ja.wikipedia.org/%'
             ORDER BY (w.wikidata_id || '/' || c.name) COLLATE \"C\""
        )
        .await,
        [
            "Q1/孤立した一覧の人",
            "Q1/月野 しずく",
            "Q1/青空 ひかり",
            "Q3/一覧の人",
            "Q3/本編の人",
            "Q3/船乗り",
        ]
    );
    // The spin-off keeps its own row, related to its original.
    assert_eq!(
        strings(
            &pool,
            "SELECT concat_ws('/', LEAST(a.wikidata_id, b.wikidata_id),
                              GREATEST(a.wikidata_id, b.wikidata_id))
             FROM work_relations r JOIN works a ON a.id = r.work_id
             JOIN works b ON b.id = r.related_work_id"
        )
        .await,
        ["Q1/Q3"]
    );
    // A second run adds no second relation.
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));
    assert_eq!(
        strings(&pool, "SELECT count(*)::text FROM work_relations").await,
        ["1"]
    );
}

async fn recorded(pool: &PgPool, sources: &Sources) -> ImportOutcome {
    let db = Db::from_pool(pool.clone());
    let mut importer = Importer::new(db, sources.clone(), Duration::from_millis(1)).unwrap();
    run_import(&mut importer).await.unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_committed_run_records_the_dump_it_read(pool: PgPool) {
    let (_, sources) = serve().await;
    let db = Db::from_pool(pool.clone());
    assert_eq!(due(&db.import_history().await.unwrap()), Due::Now);
    assert!(matches!(
        recorded(&pool, &sources).await,
        ImportOutcome::Committed
    ));
    let history = db.import_history().await.unwrap();
    assert!(history.latest.unwrap().committed);
    let committed = history.committed.clone().unwrap();
    assert!(committed.age < Duration::from_secs(60));
    assert_eq!(committed.dump_version.as_deref(), Some("\"one\""));
    assert_eq!(due(&history), Due::NotYet);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failed_or_killed_run_is_remembered(pool: PgPool) {
    let (world, sources) = serve().await;
    world.lock().unwrap().dump_missing = true;
    let db = Db::from_pool(pool.clone());
    assert!(matches!(
        recorded(&pool, &sources).await,
        ImportOutcome::FetchFailed
    ));
    assert_eq!(
        strings(
            &pool,
            "SELECT (finished_at IS NOT NULL AND NOT committed)::text FROM master_imports"
        )
        .await,
        ["true"]
    );
    assert_eq!(due(&db.import_history().await.unwrap()), Due::NotYet);
    // A day later another run starts and is killed before it can say how it ended.
    sqlx::raw_sql("UPDATE master_imports SET finished_at = now() - interval '2 days'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(due(&db.import_history().await.unwrap()), Due::Now);
    store::record_start(&pool).await.unwrap();
    assert_eq!(due(&db.import_history().await.unwrap()), Due::NotYet);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failed_write_leaves_the_run_uncommitted(pool: PgPool) {
    let (_, sources) = serve().await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql
         AS $$ BEGIN RAISE 'refused'; END $$;
         CREATE TRIGGER refuse BEFORE INSERT ON character_groups
         FOR EACH ROW EXECUTE FUNCTION refuse()",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        recorded(&pool, &sources).await,
        ImportOutcome::SaveFailed
    ));
    assert_eq!(
        strings(&pool, "SELECT committed::text FROM master_imports").await,
        ["false"]
    );
}
