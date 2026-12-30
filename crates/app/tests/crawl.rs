//! `run_crawl` against a stand-in shop and a real PostgreSQL (`docker compose up -d postgres`,
//! DATABASE_URL). Every page and name here is invented.

// The trust gate verifies every test target of a crate that has `pdd_spot` tests.
#[allow(unused_imports)]
use vstd::prelude::*;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rainbowshoes_app::crawl::{CrawlOutcome, Crawler, Shop, run_crawl};
use rainbowshoes_app::db::Db;
use rainbowshoes_app::detail::{NextPage, choose_next_page};
use rainbowshoes_app::shops::{Target, store};
use serde_json::{Value, json};
use sqlx::PgPool;

/// What the stand-in shop answers, and what it was asked. Tests change it between runs.
#[derive(Default)]
struct World {
    /// Answers by path and query. A path without one is 404.
    pages: HashMap<String, (StatusCode, String)>,
    /// (when, path and query, User-Agent)
    asked: Vec<(Instant, String, String)>,
}

type Shared = Arc<Mutex<World>>;

async fn answer(State(world): State<Shared>, uri: Uri, headers: HeaderMap) -> Response {
    let mut world = world.lock().unwrap();
    let path = uri.to_string();
    let agent = headers
        .get(header::USER_AGENT)
        .map(|value| value.to_str().unwrap().to_owned())
        .unwrap_or_default();
    world.asked.push((Instant::now(), path.clone(), agent));
    match world.pages.get(&path) {
        Some((status, body)) if status.is_redirection() => {
            (*status, [(header::LOCATION, body.clone())]).into_response()
        }
        Some((status, body)) => (*status, body.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve() -> (Shared, String) {
    let world = Shared::default();
    let app = Router::new().fallback(answer).with_state(world.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    put(
        &world,
        "/robots.txt",
        StatusCode::OK,
        "User-agent: *\nAllow: /\n",
    );
    (world, base)
}

fn put(world: &Shared, path: &str, status: StatusCode, body: &str) {
    world
        .lock()
        .unwrap()
        .pages
        .insert(path.to_owned(), (status, body.to_owned()));
}

fn paths(world: &Shared) -> Vec<String> {
    let world = world.lock().unwrap();
    world
        .asked
        .iter()
        .map(|(_, path, _)| path.clone())
        .collect()
}

fn shop(base: &str) -> Shop {
    Shop {
        base_url: base.to_owned(),
        interval: Duration::ZERO,
        daily_limit: 1_000,
    }
}

fn crawler(pool: &PgPool, base: &str) -> Crawler {
    Crawler::new(Db::from_pool(pool.clone()), shop(base)).unwrap()
}

fn entry(id: u32, name: &str, status: &str, title: &str) -> Value {
    json!({
        "id": id, "name": name, "salesStatus": status, "isDiscontinued": false,
        "getPriceIncTaxMin": 1100, "artworkTitle": title, "artworkTitleIds": "7,8",
    })
}

/// The new arrivals page, with the list escaped into an attribute as the shop does.
fn arrivals(entries: &[Value]) -> String {
    let list = Value::from(entries.to_vec())
        .to_string()
        .replace('&', "&amp;")
        .replace('\'', "&#039;");
    format!("<html><main><div id=\"new-arrivals\" data-items='{list}'></div></main></html>")
}

/// A card of the listing of a work: (ID, name, prices, status).
fn card(id: u32, name: &str, prices: &[&str], status: &str) -> String {
    let prices: String = prices
        .iter()
        .map(|price| format!("<div><p class=\"itemCard__price--incTax\">{price}</p></div>"))
        .collect();
    format!(
        "<a href=\"https://amnibus.com/products/detail/{id}\" class=\"itemCard\">\
         <img src=\"x.jpg\" alt=\"{name}\"><div class=\"itemCard__desc\">\
         <p class=\"itemCard__desc--title\">{name}</p>{prices}\
         <div class=\"itemCard__status itemCard__status--available\"><p>{status}</p></div>\
         </div></a>"
    )
}

fn work_listing(total: u32, cards: &[String]) -> String {
    format!(
        "<p>全<span id=\"total-count\" class=\"text-lg\">\n {total}\n </span>商品中</p>\
         <div class=\"itemCards\">{}</div>",
        cards.concat()
    )
}

async fn add_work(pool: &PgPool, wikidata_id: &str, name: &str, nickname: Option<&str>) {
    sqlx::query("INSERT INTO works (wikidata_id, name, source_url) VALUES ($1, $2, 'x')")
        .bind(wikidata_id)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    if let Some(nickname) = nickname {
        sqlx::query(
            "INSERT INTO work_nicknames (work_id, name)
             SELECT id, $2 FROM works WHERE wikidata_id = $1",
        )
        .bind(wikidata_id)
        .bind(nickname)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// (ID, name, work, price, status) of every offer.
type Row = (String, String, Option<String>, Option<i32>, String);

async fn offers(pool: &PgPool) -> Vec<Row> {
    sqlx::query_as(
        "SELECT o.site_product_id, p.name, w.wikidata_id, o.price, o.status
         FROM offers o JOIN products p ON p.id = o.product_id
         LEFT JOIN works w ON w.id = p.work_id
         ORDER BY o.site_product_id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

fn row(id: &str, name: &str, work: Option<&str>, price: Option<i32>, status: &str) -> Row {
    let work = work.map(str::to_owned);
    (
        id.to_owned(),
        name.to_owned(),
        work,
        price,
        status.to_owned(),
    )
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = format!("SELECT count(*) FROM {table}");
    sqlx::query_scalar(sqlx::AssertSqlSafe(query))
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn outcomes(pool: &PgPool) -> Vec<(Option<String>, Option<i32>)> {
    sqlx::query_as("SELECT outcome, items FROM crawl_runs ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

/// The listing that would be read next, with every product's page read already.
async fn next_listing(pool: &PgPool, limit: u32) -> Option<Target> {
    sqlx::query("UPDATE offers SET detail_text = 'x' WHERE detail_text IS NULL")
        .execute(pool)
        .await
        .unwrap();
    let mut crawler = crawler(pool, "http://127.0.0.1:9");
    match choose_next_page(&mut crawler, limit).await {
        NextPage::NewArrivals => Some(Target::NewArrivals),
        NextPage::Work(target) => Some(target),
        NextPage::Nothing => None,
        NextPage::Detail(id) => panic!("the page of product {id} was chosen"),
        NextPage::ReadFailed => panic!("the records weren't read"),
    }
}

async fn crawl(crawler: &mut Crawler) -> CrawlOutcome {
    run_crawl(crawler, Target::NewArrivals).await.unwrap()
}

async fn stopped(pool: &PgPool) -> bool {
    sqlx::query_scalar("SELECT stopped_at IS NOT NULL FROM crawl_sites WHERE site = 'amnibus'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_new_arrivals_are_saved_with_their_statuses_and_works(pool: PgPool) {
    let (world, base) = serve().await;
    add_work(&pool, "Q1", "星の漫画", Some("ほしまん")).await;
    add_work(&pool, "Q2", "同じ名前", None).await;
    add_work(&pool, "Q3", "同じ名前", None).await;
    let mut ended = entry(5, "終わった品", "WAITLIST", "");
    ended["isDiscontinued"] = json!(true);
    ended["getPriceIncTaxMin"] = json!(null);
    ended["artworkTitleIds"] = json!(null);
    let entries = [
        entry(1, "缶バッジ ' & \"A\"", "PRE_ORDER", "TVアニメ「星の漫画」"),
        entry(2, "タオル", "IN_STOCK", "ほしまん"),
        entry(3, "時計", "SOLD_OUT", "同じ名前"),
        entry(4, "", "IN_STOCK", "星の漫画"),
        ended,
        entry(1, "二度目の缶バッジ", "IN_STOCK", "星の漫画"),
        entry(6, &"あ".repeat(201), "IN_STOCK", "星の漫画"),
    ];
    put(
        &world,
        "/products/list",
        StatusCode::OK,
        &arrivals(&entries),
    );

    assert!(matches!(
        crawl(&mut crawler(&pool, &base)).await,
        CrawlOutcome::Committed
    ));

    assert_eq!(
        offers(&pool).await,
        [
            row(
                "1",
                "缶バッジ ' & \"A\"",
                Some("Q1"),
                Some(1100),
                "accepting_reservations"
            ),
            row("2", "タオル", Some("Q1"), Some(1100), "on_sale"),
            row("3", "時計", None, Some(1100), "out_of_stock"),
            row("5", "終わった品", None, None, "end_of_sale"),
        ]
    );
    let url: String = sqlx::query_scalar("SELECT url FROM offers WHERE site_product_id = '1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(url, "https://amnibus.com/products/detail/1");
    let works: Vec<(String, String, i32)> =
        sqlx::query_as("SELECT title_ids, title, next_page FROM site_works")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(works.len(), 1, "{works:?}");
    assert_eq!(works[0].0, "7,8");
    assert_eq!(
        outcomes(&pool).await,
        [(Some("committed".to_owned()), Some(7))]
    );
    assert_eq!(paths(&world), ["/robots.txt", "/products/list"]);
    let agent = world.lock().unwrap().asked[0].2.clone();
    assert!(
        agent.contains("https://github.com/blue-jam/rainbowshoes-v2"),
        "{agent}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_later_crawl_updates_offers_and_deletes_nothing(pool: PgPool) {
    let (world, base) = serve().await;
    add_work(&pool, "Q1", "星の漫画", None).await;
    let first = [
        entry(1, "缶バッジ", "PRE_ORDER", "星の漫画"),
        entry(2, "タオル", "IN_STOCK", "星の漫画"),
    ];
    put(&world, "/products/list", StatusCode::OK, &arrivals(&first));
    let mut crawler = crawler(&pool, &base);
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));
    let registered = |pool: PgPool| async move {
        sqlx::query_scalar::<_, String>(
            "SELECT concat(o.id, o.created_at, p.id, p.created_at)
             FROM offers o JOIN products p ON p.id = o.product_id WHERE o.site_product_id = '1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = registered(pool.clone()).await;

    // The work is unknown this time, and the price is missing.
    let mut again = entry(1, "缶バッジ(改)", "IN_STOCK", "知らない作品");
    again["getPriceIncTaxMin"] = json!(null);
    let second = [again, entry(3, "時計", "IN_STOCK", "星の漫画")];
    put(&world, "/products/list", StatusCode::OK, &arrivals(&second));
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));

    assert_eq!(
        offers(&pool).await,
        [
            row("1", "缶バッジ(改)", Some("Q1"), None, "on_sale"),
            row("2", "タオル", Some("Q1"), Some(1100), "on_sale"),
            row("3", "時計", Some("Q1"), Some(1100), "on_sale"),
        ]
    );
    assert_eq!(registered(pool.clone()).await, before);
    assert_eq!(count(&pool, "products").await, 3);
    // robots.txt is read once a day.
    assert_eq!(
        paths(&world),
        ["/robots.txt", "/products/list", "/products/list"]
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn an_empty_or_unreadable_page_saves_nothing(pool: PgPool) {
    let (world, base) = serve().await;
    let mut crawler = crawler(&pool, &base);
    put(&world, "/products/list", StatusCode::OK, &arrivals(&[]));
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::NoItems));

    let good = entry(1, "缶バッジ", "IN_STOCK", "");
    let mut no_status = good.clone();
    no_status.as_object_mut().unwrap().remove("salesStatus");
    let mut no_price = good.clone();
    no_price
        .as_object_mut()
        .unwrap()
        .remove("getPriceIncTaxMin");
    let mut bad_id = good.clone();
    bad_id["id"] = json!("../1");
    let mut nul = good.clone();
    nul["name"] = json!("a\u{0}b");
    for page in [
        arrivals(&[good.clone(), no_status]),
        arrivals(&[good.clone(), no_price]),
        arrivals(&[good.clone(), bad_id]),
        arrivals(&[good.clone(), nul]),
        "<div id=\"new-arrivals\"></div>".to_owned(),
        "<div id=\"new-arrivals\" data-items='{}'></div>".to_owned(),
        "<script>'<div id=\"new-arrivals\" data-items=\"[]\">'</script>".to_owned(),
    ] {
        put(&world, "/products/list", StatusCode::OK, &page);
        assert!(
            matches!(crawl(&mut crawler).await, CrawlOutcome::FetchFailed),
            "{page}"
        );
    }
    // A redirect is not followed, and an error page is not read.
    put(
        &world,
        "/products/list",
        StatusCode::FOUND,
        "/products/other",
    );
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::FetchFailed
    ));
    put(
        &world,
        "/products/list",
        StatusCode::INTERNAL_SERVER_ERROR,
        &arrivals(std::slice::from_ref(&good)),
    );
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::FetchFailed
    ));
    assert!(!paths(&world).contains(&"/products/other".to_owned()));

    // Only products that can't be written.
    put(
        &world,
        "/products/list",
        StatusCode::OK,
        &arrivals(&[entry(2, "", "IN_STOCK", "")]),
    );
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::NothingWritable
    ));
    assert_eq!(count(&pool, "offers").await, 0);
    assert_eq!(count(&pool, "site_works").await, 0);
    assert!(!stopped(&pool).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_database_that_fails_is_reported_and_saves_nothing(pool: PgPool) {
    let (world, base) = serve().await;
    let page = arrivals(&[entry(1, "缶バッジ", "IN_STOCK", "星の漫画")]);
    put(&world, "/products/list", StatusCode::OK, &page);
    let mut crawler = crawler(&pool, &base);
    let run = |query: &'static str| {
        let pool = pool.clone();
        async move { sqlx::raw_sql(query).execute(&pool).await.unwrap() }
    };

    // The commit fails.
    run(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'no'; END $$;
         CREATE CONSTRAINT TRIGGER at_commit AFTER INSERT ON offers
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION refuse();",
    )
    .await;
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::SaveFailed
    ));
    assert_eq!(count(&pool, "products").await, 0);
    assert_eq!(count(&pool, "site_works").await, 0);

    run("ALTER TABLE offers RENAME TO gone").await;
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::LoadFailed
    ));
}

/// The pages a refusal can look like.
#[sqlx::test(migrations = "../../migrations")]
async fn a_refusal_stops_the_crawl_until_a_person_resumes_it(pool: PgPool) {
    let (world, base) = serve().await;
    let good = arrivals(&[entry(1, "缶バッジ", "IN_STOCK", "")]);
    for (status, body) in [
        (StatusCode::FORBIDDEN, "no"),
        (StatusCode::TOO_MANY_REQUESTS, "slow down"),
        (StatusCode::ACCEPTED, ""),
        (
            StatusCode::OK,
            "<title>Just a moment...</title><div class=\"captcha\">",
        ),
        (StatusCode::OK, "<div>Please solve the reCAPTCHA</div>"),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "<script src=\"/cdn-cgi/challenge-platform/x.js\"></script>",
        ),
    ] {
        put(&world, "/products/list", status, body);
        let mut crawler = crawler(&pool, &base);
        assert!(matches!(
            crawl(&mut crawler).await,
            CrawlOutcome::FetchFailed
        ));
        assert!(stopped(&pool).await, "{status}");

        put(&world, "/products/list", StatusCode::OK, &good);
        let asked = paths(&world).len();
        assert!(matches!(
            crawl(&mut crawler).await,
            CrawlOutcome::FetchFailed
        ));
        assert_eq!(next_listing(&pool, 1_000).await, None);
        assert_eq!(paths(&world).len(), asked, "asked while stopped");
        assert!(store::resume(&pool, "amnibus").await.unwrap());
    }
    assert!(!store::resume(&pool, "amnibus").await.unwrap());

    // A refused robots.txt stops it too.
    put(&world, "/robots.txt", StatusCode::FORBIDDEN, "");
    let asked = paths(&world).len();
    assert!(matches!(
        crawl(&mut crawler(&pool, &base)).await,
        CrawlOutcome::FetchFailed
    ));
    assert!(stopped(&pool).await);
    assert_eq!(paths(&world)[asked..], ["/robots.txt"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_path_that_robots_txt_forbids_is_not_asked_for(pool: PgPool) {
    let (world, base) = serve().await;
    put(
        &world,
        "/robots.txt",
        StatusCode::OK,
        "User-agent: *\nDisallow: /products/\n",
    );
    assert!(matches!(
        crawl(&mut crawler(&pool, &base)).await,
        CrawlOutcome::FetchFailed
    ));
    assert_eq!(paths(&world), ["/robots.txt"]);

    // Nor is anything while robots.txt can't be read.
    put(&world, "/robots.txt", StatusCode::SERVICE_UNAVAILABLE, "");
    assert!(matches!(
        crawl(&mut crawler(&pool, &base)).await,
        CrawlOutcome::FetchFailed
    ));
    assert_eq!(paths(&world), ["/robots.txt", "/robots.txt"]);
    assert!(!stopped(&pool).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn requests_keep_their_distance_also_between_two_crawlers(pool: PgPool) {
    let (world, base) = serve().await;
    let page = arrivals(&[entry(1, "缶バッジ", "IN_STOCK", "")]);
    put(&world, "/products/list", StatusCode::OK, &page);
    let spaced = |interval| {
        let shop = Shop {
            interval,
            ..shop(&base)
        };
        Crawler::new(Db::from_pool(pool.clone()), shop).unwrap()
    };
    let interval = Duration::from_millis(300);
    let (mut one, mut two) = (spaced(interval), spaced(interval));
    let (first, second) = tokio::join!(crawl(&mut one), crawl(&mut two));
    assert!(matches!(first, CrawlOutcome::Committed));
    assert!(matches!(second, CrawlOutcome::Committed));
    let times: Vec<Instant> = world.lock().unwrap().asked.iter().map(|a| a.0).collect();
    assert!(times.len() >= 3, "{}", times.len());
    for pair in times.windows(2) {
        assert!(pair[1] - pair[0] >= interval, "{:?}", pair[1] - pair[0]);
    }

    // A longer delay in robots.txt wins.
    put(
        &world,
        "/robots.txt",
        StatusCode::OK,
        "User-agent: *\nCrawl-delay: 1\n",
    );
    let asked = times.len();
    let mut slow = spaced(Duration::from_millis(10));
    assert!(matches!(crawl(&mut slow).await, CrawlOutcome::Committed));
    assert!(matches!(crawl(&mut slow).await, CrawlOutcome::Committed));
    let times: Vec<Instant> = world.lock().unwrap().asked[asked..]
        .iter()
        .map(|a| a.0)
        .collect();
    assert_eq!(times.len(), 3);
    for pair in times.windows(2) {
        assert!(
            pair[1] - pair[0] >= Duration::from_secs(1),
            "{:?}",
            pair[1] - pair[0]
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_day_has_a_limit_of_requests(pool: PgPool) {
    let (world, base) = serve().await;
    let page = arrivals(&[entry(1, "缶バッジ", "IN_STOCK", "")]);
    put(&world, "/products/list", StatusCode::OK, &page);
    let shop = Shop {
        daily_limit: 3,
        ..shop(&base)
    };
    let mut crawler = Crawler::new(Db::from_pool(pool.clone()), shop).unwrap();
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::FetchFailed
    ));
    assert_eq!(paths(&world).len(), 3);
    assert_eq!(next_listing(&pool, 3).await, None);
    assert!(!stopped(&pool).await);

    // The next day has its own count.
    sqlx::query("UPDATE crawl_sites SET day = day - 1")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));
}

#[sqlx::test(migrations = "../../migrations")]
async fn works_are_visited_page_by_page_and_once_a_day(pool: PgPool) {
    let (world, base) = serve().await;
    add_work(&pool, "Q1", "星の漫画", None).await;
    let listed = [entry(100, "缶バッジ", "PRE_ORDER", "TVアニメ「星の漫画」")];
    put(&world, "/products/list", StatusCode::OK, &arrivals(&listed));
    let cards: Vec<String> = (1..=50)
        .map(|id| card(id, "缶バッジ", &["¥ 990（税込）"], "在庫あり"))
        .collect();
    put(
        &world,
        "/products/title/7,8?page=1",
        StatusCode::OK,
        &work_listing(51, &cards),
    );
    let last = [card(
        51,
        "タオル &amp; 時計",
        &["BOX(10個入) ¥ 18,975（税込）", "¥ 1,650（税込）"],
        "残りわずか",
    )];
    put(
        &world,
        "/products/title/7,8?page=2",
        StatusCode::OK,
        &work_listing(51, &last),
    );

    let mut crawler = crawler(&pool, &base);
    let next = || async { next_listing(&pool, 1_000).await };
    let target = |page| {
        Some(Target::Work {
            title_ids: "7,8".to_owned(),
            title: "TVアニメ「星の漫画」".to_owned(),
            page,
        })
    };
    assert_eq!(next().await, Some(Target::NewArrivals));
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));
    for page in [1, 2] {
        assert_eq!(next().await, target(page));
        let outcome = run_crawl(&mut crawler, target(page).unwrap())
            .await
            .unwrap();
        assert!(matches!(outcome, CrawlOutcome::Committed));
    }
    assert_eq!(next().await, None);
    let saved = offers(&pool).await;
    assert_eq!(saved.len(), 52);
    assert!(saved.contains(&row(
        "51",
        "タオル & 時計",
        Some("Q1"),
        Some(1650),
        "on_sale"
    )));
    assert!(saved.contains(&row("1", "缶バッジ", Some("Q1"), Some(990), "on_sale")));

    // An hour later the new arrivals are due, and a day later the work.
    sqlx::query("UPDATE crawl_runs SET started_at = started_at - interval '1 hour'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(next().await, Some(Target::NewArrivals));
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));
    assert_eq!(next().await, None);
    sqlx::query("UPDATE site_works SET cycle_started_at = cycle_started_at - interval '1 day'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(next().await, target(1));

    // A visit that fails is not tried again until the next day.
    put(
        &world,
        "/products/title/7,8?page=1",
        StatusCode::OK,
        "<p>changed</p>",
    );
    let outcome = run_crawl(&mut crawler, target(1).unwrap()).await.unwrap();
    assert!(matches!(outcome, CrawlOutcome::FetchFailed));
    assert_eq!(next().await, None);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_work_listing_that_is_not_read_whole_saves_nothing(pool: PgPool) {
    let (world, base) = serve().await;
    let good = card(1, "缶バッジ", &["¥ 990（税込）"], "在庫あり");
    let mut crawler = crawler(&pool, &base);
    let target = Target::Work {
        title_ids: "7".to_owned(),
        title: "星の漫画".to_owned(),
        page: 1,
    };
    for page in [
        work_listing(2, &[good.clone(), good.replace("itemCard__status", "x")]),
        work_listing(
            2,
            &[good.clone(), good.replace("itemCard__desc--title", "x")],
        ),
        work_listing(2, &[good.clone(), good.replace("¥ 990（税込）", "未定")]),
        work_listing(2, &[good.clone(), good.replace("/detail/1", "/list")]),
        work_listing(1, &[good.replace("/detail/1\"", "/detail/\"")]),
        work_listing(2, &[good.clone(), good.replace("</a>", "")]),
        work_listing(2, &[]),
        // The status block is closed before the only paragraph, and the card has no price.
        work_listing(
            1,
            &[good.replace("<p>在庫あり</p></div>", "</div><p>予約特典つき</p>")],
        ),
        work_listing(1, &[card(1, "缶バッジ", &[], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["10個入"], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["¥ 990 / ¥ 90"], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["¥ 18，975"], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["¥ 18 975"], "在庫あり")]),
        work_listing(
            1,
            &[card(
                1,
                "缶バッジ",
                &["¥ 1,000（税抜）1,100（税込）"],
                "在庫あり",
            )],
        ),
        work_listing(
            1,
            &[card(1, "缶バッジ", &["¥ 1,000（税込）〜2,000"], "在庫あり")],
        ),
        work_listing(1, &[card(1, "缶バッジ", &["¥ 1,000（"], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["¥ 18,97（税込）"], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["¥ 18,,975"], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["¥ ,990"], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["¥ 990,"], "在庫あり")]),
        work_listing(1, &[card(1, "缶バッジ", &["¥ 990"], " ")]),
        work_listing(2, &[good.clone(), good.clone()]),
        // A card outside the block of cards is not of this listing.
        work_listing(2, std::slice::from_ref(&good)) + &card(9, "おすすめ", &["¥ 1"], "在庫あり"),
        work_listing(2, std::slice::from_ref(&good)),
        work_listing(0, std::slice::from_ref(&good)),
        work_listing(
            2,
            &[
                good.clone(),
                good.replace("<a href", "<div href")
                    .replace("</a>", "</div>"),
            ],
        ),
        format!("<div class=\"itemCards\">{good}</div>"),
    ] {
        put(&world, "/products/title/7?page=1", StatusCode::OK, &page);
        let outcome = run_crawl(&mut crawler, target.clone()).await.unwrap();
        assert!(matches!(outcome, CrawlOutcome::FetchFailed), "{page}");
    }
    put(
        &world,
        "/products/title/7?page=1",
        StatusCode::OK,
        &work_listing(0, &[]),
    );
    let outcome = run_crawl(&mut crawler, target).await.unwrap();
    assert!(matches!(outcome, CrawlOutcome::NoItems));
    assert_eq!(count(&pool, "offers").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_page_that_asks_for_a_person_stops_the_crawl_wherever_it_comes(pool: PgPool) {
    let (world, base) = serve().await;
    let challenge = "<html><title>Just a moment...</title></html>";
    for (path, status) in [
        ("/robots.txt", StatusCode::OK),
        ("/robots.txt", StatusCode::SERVICE_UNAVAILABLE),
        ("/products/list", StatusCode::SERVICE_UNAVAILABLE),
    ] {
        put(&world, "/robots.txt", StatusCode::OK, "User-agent: *\n");
        put(&world, path, status, challenge);
        let outcome = crawl(&mut crawler(&pool, &base)).await;
        assert!(matches!(outcome, CrawlOutcome::FetchFailed));
        assert!(stopped(&pool).await, "{path} {status}");
        assert!(store::resume(&pool, "amnibus").await.unwrap());
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_work_is_not_visited_until_its_page_is_asked_for(pool: PgPool) {
    let (world, base) = serve().await;
    let listed = [entry(1, "缶バッジ", "IN_STOCK", "星の漫画")];
    put(&world, "/products/list", StatusCode::OK, &arrivals(&listed));
    assert!(matches!(
        crawl(&mut crawler(&pool, &base)).await,
        CrawlOutcome::Committed
    ));
    let next = || async { next_listing(&pool, 1_000).await };
    let target = next().await.unwrap();
    put(&world, "/robots.txt", StatusCode::SERVICE_UNAVAILABLE, "");
    let outcome = run_crawl(&mut crawler(&pool, &base), target.clone())
        .await
        .unwrap();
    assert!(matches!(outcome, CrawlOutcome::FetchFailed));
    assert_eq!(next().await, Some(target));
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_works_leave_the_new_arrivals_their_requests(pool: PgPool) {
    let (world, base) = serve().await;
    let listed = [entry(1, "缶バッジ", "IN_STOCK", "星の漫画")];
    put(&world, "/products/list", StatusCode::OK, &arrivals(&listed));
    assert!(matches!(
        crawl(&mut crawler(&pool, &base)).await,
        CrawlOutcome::Committed
    ));
    // Between 3 and 26 requests are kept for the rest of the day.
    let next = || async { next_listing(&pool, 100).await };
    let used = |requests: i32| {
        let pool = pool.clone();
        async move {
            sqlx::query("UPDATE crawl_sites SET requests = $1")
                .bind(requests)
                .execute(&pool)
                .await
                .unwrap()
        }
    };
    used(73).await;
    assert!(matches!(next().await, Some(Target::Work { .. })));
    used(97).await;
    assert_eq!(next().await, None);
    sqlx::query("UPDATE crawl_runs SET started_at = started_at - interval '1 hour'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(next().await, Some(Target::NewArrivals));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_challenge_is_recognised_in_any_answer(pool: PgPool) {
    let (world, base) = serve().await;
    for (path, status, body) in [
        ("/robots.txt", StatusCode::NOT_FOUND, "<div class=captcha>"),
        ("/robots.txt", StatusCode::OK, "\u{feff}<div class=captcha>"),
        (
            "/robots.txt",
            StatusCode::SERVICE_UNAVAILABLE,
            "{\"url\":\"https://captcha.invalid/\"}",
        ),
    ] {
        put(&world, "/robots.txt", StatusCode::OK, "User-agent: *\n");
        put(&world, path, status, body);
        let asked = paths(&world).len();
        let outcome = crawl(&mut crawler(&pool, &base)).await;
        assert!(matches!(outcome, CrawlOutcome::FetchFailed));
        assert!(stopped(&pool).await, "{path} {status}");
        assert_eq!(paths(&world)[asked..], ["/robots.txt"]);
        assert!(store::resume(&pool, "amnibus").await.unwrap());
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_refusal_that_could_not_be_recorded_is_not_forgotten(pool: PgPool) {
    let (world, base) = serve().await;
    put(&world, "/products/list", StatusCode::FORBIDDEN, "no");
    let run = |query: &'static str| {
        let pool = pool.clone();
        async move { sqlx::raw_sql(query).execute(&pool).await.unwrap() }
    };
    run(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'no'; END $$;
         CREATE TRIGGER no_stop BEFORE UPDATE OF stopped_at ON crawl_sites
         FOR EACH ROW WHEN (NEW.stopped_at IS NOT NULL) EXECUTE FUNCTION refuse();",
    )
    .await;
    let mut crawler = crawler(&pool, &base);
    let mut fail = async || {
        let outcome = crawl(&mut crawler).await;
        assert!(matches!(outcome, CrawlOutcome::FetchFailed));
    };
    fail().await;
    fail().await;
    assert!(!stopped(&pool).await);
    run("DROP TRIGGER no_stop ON crawl_sites").await;
    fail().await;
    assert!(stopped(&pool).await);
    assert_eq!(paths(&world), ["/robots.txt", "/products/list"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_forbidden_work_does_not_keep_the_others_waiting(pool: PgPool) {
    let (world, base) = serve().await;
    let listed = [entry(1, "缶バッジ", "IN_STOCK", "星の漫画")];
    put(&world, "/products/list", StatusCode::OK, &arrivals(&listed));
    put(
        &world,
        "/robots.txt",
        StatusCode::OK,
        "User-agent: *\nDisallow: /products/title/\n",
    );
    let mut crawler = crawler(&pool, &base);
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));
    let next = || async { next_listing(&pool, 1_000).await };
    let target = next().await.unwrap();
    let outcome = run_crawl(&mut crawler, target).await.unwrap();
    assert!(matches!(outcome, CrawlOutcome::FetchFailed));
    assert_eq!(next().await, None);
    assert_eq!(paths(&world), ["/robots.txt", "/products/list"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_crawl_that_asks_nothing_delays_nothing(pool: PgPool) {
    let (world, base) = serve().await;
    store::stop(&pool, "amnibus", "test").await.unwrap();
    let shop = Shop {
        interval: Duration::from_secs(30),
        ..shop(&base)
    };
    let mut crawler = Crawler::new(Db::from_pool(pool.clone()), shop).unwrap();
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::FetchFailed
    ));
    assert!(paths(&world).is_empty());
    let due: bool =
        sqlx::query_scalar("SELECT next_request_at <= clock_timestamp() FROM crawl_sites")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(due);
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_next_page_follows_only_a_page_that_was_saved_or_had_nothing_to_save(pool: PgPool) {
    let (world, base) = serve().await;
    let listed = [entry(1, "缶バッジ", "IN_STOCK", "星の漫画")];
    put(&world, "/products/list", StatusCode::OK, &arrivals(&listed));
    let mut crawler = crawler(&pool, &base);
    assert!(matches!(crawl(&mut crawler).await, CrawlOutcome::Committed));
    let run = |query: &'static str| {
        let pool = pool.clone();
        async move { sqlx::raw_sql(query).execute(&pool).await.unwrap() }
    };
    let next_page = || async {
        sqlx::query_scalar::<_, i32>("SELECT next_page FROM site_works WHERE title_ids = '7,8'")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let target = Target::Work {
        title_ids: "7,8".to_owned(),
        title: "星の漫画".to_owned(),
        page: 1,
    };
    let page = |name: &str| {
        let cards: Vec<String> = (1..=50)
            .map(|id| card(id, name, &["¥ 990（税込）"], "在庫あり"))
            .collect();
        work_listing(51, &cards)
    };

    // Names too long to be saved: there is nothing to write, and the listing goes on.
    let path = "/products/title/7,8?page=1";
    put(&world, path, StatusCode::OK, &page(&"あ".repeat(10_000)));
    let outcome = run_crawl(&mut crawler, target.clone()).await.unwrap();
    assert!(matches!(outcome, CrawlOutcome::NothingWritable));
    assert_eq!(next_page().await, 2);

    // A page that isn't saved is not left behind for the one after it.
    put(&world, path, StatusCode::OK, &page("缶バッジ"));
    run(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'no'; END $$;
         CREATE CONSTRAINT TRIGGER at_commit AFTER INSERT ON offers
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION refuse();",
    )
    .await;
    let outcome = run_crawl(&mut crawler, target.clone()).await.unwrap();
    assert!(matches!(outcome, CrawlOutcome::SaveFailed));
    assert_eq!(next_page().await, 1);

    run("UPDATE site_works SET next_page = 2; ALTER TABLE offers RENAME TO gone").await;
    let outcome = run_crawl(&mut crawler, target).await.unwrap();
    assert!(matches!(outcome, CrawlOutcome::LoadFailed));
    assert_eq!(next_page().await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failure_does_not_shorten_the_delay_robots_txt_asks_for(pool: PgPool) {
    let (world, base) = serve().await;
    put(
        &world,
        "/robots.txt",
        StatusCode::OK,
        "User-agent: *\nCrawl-delay: 900\n",
    );
    put(
        &world,
        "/products/list",
        StatusCode::INTERNAL_SERVER_ERROR,
        "",
    );
    let shop = Shop {
        interval: Duration::from_millis(1),
        ..shop(&base)
    };
    let mut crawler = Crawler::new(Db::from_pool(pool.clone()), shop).unwrap();
    // The request after robots.txt would wait 900 seconds: give it its turn at once.
    sqlx::raw_sql(
        "CREATE FUNCTION no_wait() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN
             IF OLD.requests = 1 AND NEW.requests = 1 THEN
                 NEW.next_request_at = clock_timestamp();
             END IF;
             RETURN NEW;
         END $$;
         CREATE TRIGGER no_wait BEFORE UPDATE ON crawl_sites
         FOR EACH ROW EXECUTE FUNCTION no_wait();",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::FetchFailed
    ));
    let rest: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM next_request_at - clock_timestamp())::float8 FROM crawl_sites",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(rest > 890.0, "{rest}");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failed_page_leaves_the_shop_alone_for_a_while(pool: PgPool) {
    let (world, base) = serve().await;
    put(&world, "/robots.txt", StatusCode::OK, "User-agent: *\n");
    put(
        &world,
        "/products/list",
        StatusCode::INTERNAL_SERVER_ERROR,
        "",
    );
    let shop = Shop {
        interval: Duration::from_secs(1),
        ..shop(&base)
    };
    let mut crawler = Crawler::new(Db::from_pool(pool.clone()), shop).unwrap();
    assert!(matches!(
        crawl(&mut crawler).await,
        CrawlOutcome::FetchFailed
    ));
    let rest: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM next_request_at - clock_timestamp())::float8 FROM crawl_sites",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(rest > 18.0, "{rest}");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_redirect_to_a_challenge_stops_the_crawl(pool: PgPool) {
    let (world, base) = serve().await;
    put(&world, "/robots.txt", StatusCode::OK, "User-agent: *\n");
    put(
        &world,
        "/products/list",
        StatusCode::FOUND,
        "/Captcha?back=1",
    );
    assert!(matches!(
        crawl(&mut crawler(&pool, &base)).await,
        CrawlOutcome::FetchFailed
    ));
    assert!(stopped(&pool).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn every_quoted_name_counts_toward_naming_a_work(pool: PgPool) {
    let (world, base) = serve().await;
    add_work(&pool, "Q1", "作品1", None).await;
    add_work(&pool, "Q9", "作品9", None).await;
    let title: String = (1..=9).map(|n| format!("「作品{n}」")).collect();
    let listed = [entry(1, "缶バッジ", "IN_STOCK", &title)];
    put(&world, "/products/list", StatusCode::OK, &arrivals(&listed));
    assert!(matches!(
        crawl(&mut crawler(&pool, &base)).await,
        CrawlOutcome::Committed
    ));
    assert_eq!(
        offers(&pool).await,
        [row("1", "缶バッジ", None, Some(1100), "on_sale")]
    );
}
