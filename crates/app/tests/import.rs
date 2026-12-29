//! `import_masters` against stand-in Wikidata and Wikipedia servers and a real PostgreSQL
//! (`docker compose up -d postgres`, DATABASE_URL). Every name here is invented.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use rainbowshoes_app::db::Db;
use rainbowshoes_app::import::{ImportOutcome, Importer, import_masters};
use rainbowshoes_app::masters::fetch::Sources;
use rainbowshoes_app::masters::store;
use serde_json::{Value, json};
use sqlx::PgPool;

/// What the stand-in servers answer. Tests change it between runs.
#[derive(Default)]
struct World {
    work_name: String,
    /// The wikitext of the manga's article.
    article: String,
    /// The Wikidata reading of the second character.
    reading: Option<String>,
    wiki_fails: bool,
    /// How many requests are still answered with 429.
    busy: u32,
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
        vec![json!({ "w": item("Q1"), "l": text(&world.work_name), "article": text("星の漫画") })]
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
    } else {
        Vec::new()
    };
    Json(json!({ "results": { "bindings": rows } })).into_response()
}

async fn wiki(State(world): State<Shared>) -> Response {
    let world = world.lock().unwrap();
    if world.wiki_fails {
        return StatusCode::NOT_FOUND.into_response();
    }
    Json(json!({ "query": { "pages": [{
        "title": "星の漫画",
        "revisions": [{ "slots": { "main": { "content": world.article } } }],
    }] } }))
    .into_response()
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
        .route("/api", post(wiki))
        .with_state(world.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let sources = Sources {
        sparql: format!("{base}/sparql"),
        wiki_api: format!("{base}/api"),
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
    let db = Db::from_pool(pool.clone());
    assert!(!db.masters_imported_this_week().await.unwrap());

    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::Committed
    ));

    assert!(db.masters_imported_this_week().await.unwrap());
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
    world.lock().unwrap().wiki_fails = true;
    assert!(matches!(
        run(&pool, &sources).await,
        ImportOutcome::FetchFailed
    ));
    assert_eq!(row_counts(&pool).await, ["0"; 7]);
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
    sqlx::raw_sql("DROP TABLE group_members, character_groups")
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
