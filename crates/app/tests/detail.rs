//! Reading products' own pages and choosing the next page, against a stand-in shop and a real
//! PostgreSQL (`docker compose up -d postgres`, DATABASE_URL). Every page and name here is
//! invented.

// The trust gate verifies every test target of a crate that has `pdd_spot` tests.
#[allow(unused_imports)]
use vstd::prelude::*;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rainbowshoes_app::crawl::{Crawler, Shop, crawl_next, run_detail};
use rainbowshoes_app::db::Db;
use rainbowshoes_app::detail::{DetailOutcome, NextPage, choose_next_page, read_waiting};
use rainbowshoes_app::shops::{Target, amnibus, store};
use sqlx::PgPool;

/// What the stand-in shop answers, and what it was asked.
#[derive(Default)]
struct World {
    /// Answers by path and query. A path without one is 404.
    pages: HashMap<String, (StatusCode, String)>,
    asked: Vec<String>,
}

type Shared = Arc<Mutex<World>>;

async fn answer(State(world): State<Shared>, uri: Uri) -> Response {
    let mut world = world.lock().unwrap();
    let path = uri.to_string();
    world.asked.push(path.clone());
    match world.pages.get(&path) {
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

fn asked(world: &Shared) -> Vec<String> {
    world.lock().unwrap().asked.clone()
}

fn crawler_with(pool: &PgPool, base: &str, interval: Duration, daily_limit: i32) -> Crawler {
    let shop = Shop {
        base_url: base.to_owned(),
        interval,
        daily_limit,
    };
    Crawler::new(Db::from_pool(pool.clone()), shop).unwrap()
}

fn crawler(pool: &PgPool, base: &str) -> Crawler {
    crawler_with(pool, base, Duration::ZERO, 1_000)
}

/// A product's page, laid out as the shop's is, with invented contents.
fn page(id: &str, note: &str) -> String {
    format!(
        "<html><head>\
         <meta property=\"og:url\" content=\"https://amnibus.com/products/detail/{id}\">\
         <script type=\"application/ld+json\">{{\"description\":\"<div>\"}}</script>\
         </head><body><header>ヘッダー</header><div class=\"detailNote\">{note}</div>\
         <div>ほかの商品</div></body></html>"
    )
}

const NOTE: &str = "<section><h2>本文</h2><p>星の\n  缶バッジ<br>全2種</p></section>\
    <div class=\"detailSpec\"><dl><dt>素材</dt><dd>ブリキ &amp; 紙</dd></dl></div>\
    <div class=\"detailSupplement\">※画像はイメージです。</div>\
    <div class=\"detailCompany\"><div><img src=\"logo.png\" alt=\"ロゴ\">会社の欄</div>会社名</div>\
    <section class=\"detailPresent\"><table><tr><td>特典</td><td>カード</td></tr></table></section>\
    <div class=\"detail-spec\"><script>var x = 1;</script><style>p{}</style>　全角の字下げ</div>";

const READ: &str = "本文\n星の 缶バッジ\n全2種\n素材\nブリキ & 紙\n※画像はイメージです。\n\
    特典 カード\n\u{3000}全角の字下げ";

/// A product and its offer, first registered `age` hours ago.
async fn offer(pool: &PgPool, id: &str, age: i32) {
    sqlx::query(
        "WITH product AS (INSERT INTO products (name) VALUES ('缶バッジ') RETURNING id)
         INSERT INTO offers (product_id, site, site_product_id, url, price, status, created_at)
         SELECT id, 'amnibus', $1, 'https://example.invalid/' || $1, 990, 'on_sale',
                now() - make_interval(hours => $2)
         FROM product",
    )
    .bind(id)
    .bind(age)
    .execute(pool)
    .await
    .unwrap();
}

/// (text, tries, days since the latest try)
async fn record(pool: &PgPool, id: &str) -> (Option<String>, i32, Option<i32>) {
    sqlx::query_as(
        "SELECT detail_text, detail_tries,
                (now() AT TIME ZONE 'Asia/Tokyo')::date - detail_tried_on
         FROM offers WHERE site_product_id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn set(pool: &PgPool, query: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(query.to_owned()))
        .execute(pool)
        .await
        .unwrap();
}

async fn run(crawler: &mut Crawler, id: &str) -> DetailOutcome {
    run_detail(crawler, id).await.unwrap()
}

async fn stopped(pool: &PgPool) -> bool {
    sqlx::query_scalar("SELECT stopped_at IS NOT NULL FROM crawl_sites")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Seconds until the shop may be asked again.
async fn rest(pool: &PgPool) -> f64 {
    sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM next_request_at - clock_timestamp())::float8 FROM crawl_sites",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn chosen(pool: &PgPool) -> Option<String> {
    let mut crawler = crawler(pool, "http://127.0.0.1:9");
    match choose_next_page(&mut crawler, 1_000).await {
        NextPage::Detail(id) => Some(id),
        NextPage::Nothing => None,
        _ => panic!("another page than a product's was chosen"),
    }
}

/// Records that the new arrivals were just read.
async fn arrivals_read(pool: &PgPool) {
    set(
        pool,
        "INSERT INTO crawl_runs (site, page) VALUES ('amnibus', 1)",
    )
    .await;
}

#[test]
fn the_description_is_read_whole_but_the_companys_block() {
    let detail = amnibus::product_page(&page("132", NOTE)).unwrap();
    assert_eq!(detail.product_id, "132");
    assert_eq!(detail.text, READ);
}

#[test]
fn a_page_without_its_product_or_its_description_is_not_read() {
    let good = page("1", "本文");
    for bad in [
        good.replace("og:url", "og:title"),
        good.replace("/products/detail/1", "/products/detail/"),
        good.replace("/products/detail/1", "/products/detail/1?a=2"),
        good.replace("/products/detail/1", "/products/list"),
        good.replace("class=\"detailNote\"", "class=\"note\""),
        good.split("本文").next().unwrap().to_owned(),
    ] {
        assert!(amnibus::product_page(&bad).is_err(), "{bad}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_products_page_is_saved_and_nothing_else_changes(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    offer(&pool, "2", 0).await;
    put(
        &world,
        "/products/detail/1",
        StatusCode::OK,
        &page("1", NOTE),
    );
    let columns = "SELECT url || ' ' || price || ' ' || status || ' ' || created_at || ' '
                          || updated_at
                   FROM offers ORDER BY site_product_id";
    let before: Vec<String> = sqlx::query_scalar(columns).fetch_all(&pool).await.unwrap();

    let mut crawler = crawler(&pool, &base);
    assert!(matches!(
        run(&mut crawler, "1").await,
        DetailOutcome::Committed
    ));
    assert_eq!(asked(&world), ["/robots.txt", "/products/detail/1"]);
    assert_eq!(
        record(&pool, "1").await,
        (Some(READ.to_owned()), 1, Some(0))
    );
    assert_eq!(record(&pool, "2").await, (None, 0, None));
    let after: Vec<String> = sqlx::query_scalar(columns).fetch_all(&pool).await.unwrap();
    assert_eq!(after, before);

    // A text that is there is not written over.
    assert!(
        !store::save_detail(&pool, "amnibus", "1", "別の文章")
            .await
            .unwrap()
    );
    assert_eq!(record(&pool, "1").await.0, Some(READ.to_owned()));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_page_that_cannot_be_used_saves_nothing(pool: PgPool) {
    let (world, base) = serve().await;
    let pages = [
        ("1", page("9", "本文")),
        ("2", page("2", " <p>　</p> ")),
        ("3", page("3", "a\0b")),
        ("4", page("4", &"字".repeat(20_001))),
        ("5", "<p>changed</p>".to_owned()),
    ];
    for (id, body) in &pages {
        offer(&pool, id, 0).await;
        put(
            &world,
            &format!("/products/detail/{id}"),
            StatusCode::OK,
            body,
        );
    }
    let mut crawler = crawler(&pool, &base);
    assert!(matches!(
        run(&mut crawler, "1").await,
        DetailOutcome::OtherProduct
    ));
    for id in ["2", "3", "4"] {
        assert!(matches!(
            run(&mut crawler, id).await,
            DetailOutcome::Unusable
        ));
    }
    assert!(matches!(
        run(&mut crawler, "5").await,
        DetailOutcome::FetchFailed
    ));
    for (id, _) in &pages {
        assert_eq!(record(&pool, id).await, (None, 1, Some(0)), "{id}");
    }
    assert!(!stopped(&pool).await);
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_longest_text_is_saved(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    let text = "字".repeat(20_000);
    put(
        &world,
        "/products/detail/1",
        StatusCode::OK,
        &page("1", &text),
    );
    assert!(matches!(
        run(&mut crawler(&pool, &base), "1").await,
        DetailOutcome::Committed
    ));
    assert_eq!(record(&pool, "1").await.0, Some(text));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failed_save_is_not_a_success(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    put(
        &world,
        "/products/detail/1",
        StatusCode::OK,
        &page("1", "本文"),
    );
    set(
        &pool,
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'no'; END $$;
         CREATE TRIGGER no_text BEFORE UPDATE OF detail_text ON offers
         FOR EACH ROW EXECUTE FUNCTION refuse();",
    )
    .await;
    assert!(matches!(
        run(&mut crawler(&pool, &base), "1").await,
        DetailOutcome::SaveFailed
    ));
    assert_eq!(record(&pool, "1").await, (None, 1, Some(0)));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_missing_page_leaves_the_shop_alone_and_a_challenge_stops_the_crawl(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    offer(&pool, "2", 0).await;
    let interval = Duration::from_millis(200);
    let mut crawler = crawler_with(&pool, &base, interval, 1_000);
    assert!(matches!(
        run(&mut crawler, "1").await,
        DetailOutcome::FetchFailed
    ));
    // 20 intervals.
    assert!(rest(&pool).await > 2.0);
    assert!(!stopped(&pool).await);

    set(&pool, "UPDATE crawl_sites SET next_request_at = now()").await;
    put(
        &world,
        "/products/detail/2",
        StatusCode::OK,
        "<div class=\"captcha\">",
    );
    assert!(matches!(
        run(&mut crawler, "2").await,
        DetailOutcome::FetchFailed
    ));
    assert!(stopped(&pool).await);
    assert_eq!(record(&pool, "2").await, (None, 1, Some(0)));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_page_that_is_not_asked_for_is_not_a_try(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    offer(&pool, "x", 0).await;
    set(
        &pool,
        "UPDATE offers SET detail_tries = 2,
             detail_tried_on = (now() AT TIME ZONE 'Asia/Tokyo')::date - 3",
    )
    .await;
    set(&pool, "UPDATE crawl_sites SET stopped_at = now()").await;
    let mut crawler = crawler(&pool, &base);
    assert!(matches!(
        run(&mut crawler, "1").await,
        DetailOutcome::FetchFailed
    ));
    assert_eq!(record(&pool, "1").await, (None, 2, Some(3)));
    assert!(asked(&world).is_empty());

    // An ID that is not digits is a try, whatever the last page left behind.
    assert!(matches!(
        run(&mut crawler, "x").await,
        DetailOutcome::FetchFailed
    ));
    assert_eq!(record(&pool, "x").await, (None, 3, Some(0)));
    assert!(asked(&world).is_empty());

    // So is a path that robots.txt forbids.
    set(&pool, "UPDATE crawl_sites SET stopped_at = NULL").await;
    put(
        &world,
        "/robots.txt",
        StatusCode::OK,
        "User-agent: *\nDisallow: /products/detail/\n",
    );
    assert!(matches!(
        run(&mut crawler, "1").await,
        DetailOutcome::FetchFailed
    ));
    assert_eq!(record(&pool, "1").await, (None, 3, Some(0)));
    assert_eq!(asked(&world), ["/robots.txt"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_try_that_ends_after_midnight_counts_for_the_day_it_ends(pool: PgPool) {
    offer(&pool, "1", 0).await;
    let attempt = store::record_try(&pool, "amnibus", "1").await.unwrap();
    set(
        &pool,
        "UPDATE offers SET detail_tried_on = detail_tried_on - 1",
    )
    .await;
    store::record_try_end(&pool, attempt, "amnibus", "1", "fetch_failed", true)
        .await
        .unwrap();
    assert_eq!(record(&pool, "1").await, (None, 1, Some(0)));
}

#[sqlx::test(migrations = "../../migrations")]
async fn untried_products_come_first_then_the_newest(pool: PgPool) {
    arrivals_read(&pool).await;
    offer(&pool, "1", 5).await;
    offer(&pool, "2", 1).await;
    offer(&pool, "3", 0).await;
    offer(&pool, "4", 0).await;
    set(
        &pool,
        "UPDATE offers SET detail_tries = 1,
             detail_tried_on = (now() AT TIME ZONE 'Asia/Tokyo')::date - 1
         WHERE site_product_id = '3';
         UPDATE offers SET detail_tries = 1,
             detail_tried_on = (now() AT TIME ZONE 'Asia/Tokyo')::date
         WHERE site_product_id = '4';",
    )
    .await;
    for id in ["2", "1", "3"] {
        assert_eq!(chosen(&pool).await.as_deref(), Some(id));
        set(
            &pool,
            &format!("UPDATE offers SET detail_text = 'x' WHERE site_product_id = '{id}'"),
        )
        .await;
    }
    assert_eq!(chosen(&pool).await, None);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_product_is_given_up_after_five_tries_until_it_is_put_back(pool: PgPool) {
    arrivals_read(&pool).await;
    offer(&pool, "4", 0).await;
    offer(&pool, "5", 0).await;
    set(
        &pool,
        "UPDATE offers SET detail_tries = site_product_id::int,
             detail_tried_on = (now() AT TIME ZONE 'Asia/Tokyo')::date - 1",
    )
    .await;
    assert_eq!(chosen(&pool).await.as_deref(), Some("4"));
    set(
        &pool,
        "UPDATE offers SET detail_text = 'x' WHERE site_product_id = '4'",
    )
    .await;
    assert_eq!(chosen(&pool).await, None);

    let db = Db::from_pool(pool.clone());
    assert_eq!(db.retry_details("amnibus").await.unwrap(), 1);
    assert_eq!(chosen(&pool).await.as_deref(), Some("5"));
    assert_eq!(record(&pool, "4").await.1, 4);
    assert_eq!(db.retry_details("amnibus").await.unwrap(), 0);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_run_of_a_products_page_is_not_a_run_of_the_new_arrivals(pool: PgPool) {
    offer(&pool, "1", 0).await;
    let attempt = store::record_try(&pool, "amnibus", "1").await.unwrap();
    store::record_try_end(&pool, attempt, "amnibus", "1", "fetch_failed", true)
        .await
        .unwrap();
    let mut crawler = crawler(&pool, "http://127.0.0.1:9");
    assert!(matches!(
        choose_next_page(&mut crawler, 1_000).await,
        NextPage::NewArrivals
    ));
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_loop_reads_only_the_chosen_page_and_keeps_the_crawlers_limit(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    arrivals_read(&pool).await;
    put(
        &world,
        "/products/detail/1",
        StatusCode::OK,
        &page("1", "本文"),
    );
    // Of 40 requests, those of the rest of the day are kept: at most 26.
    let mut crawler = crawler_with(&pool, &base, Duration::ZERO, 40);
    crawl_next(&mut crawler).await.unwrap();
    assert_eq!(asked(&world), ["/robots.txt", "/products/detail/1"]);
    assert_eq!(record(&pool, "1").await.0.as_deref(), Some("本文"));

    // Nothing waits.
    crawl_next(&mut crawler).await.unwrap();
    assert_eq!(asked(&world).len(), 2);

    // The new arrivals are due, but the day's requests are used up.
    set(
        &pool,
        "UPDATE crawl_runs SET started_at = started_at - interval '1 hour'",
    )
    .await;
    set(&pool, "UPDATE crawl_sites SET requests = 40").await;
    crawl_next(&mut crawler).await.unwrap();
    assert_eq!(asked(&world).len(), 2);

    set(&pool, "UPDATE crawl_sites SET requests = 39").await;
    crawl_next(&mut crawler).await.unwrap();
    assert_eq!(asked(&world)[2..], ["/products/list"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_text_that_no_offer_waits_for_is_not_a_success(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    set(&pool, "UPDATE offers SET detail_text = 'もう読んだ'").await;
    put(
        &world,
        "/products/detail/1",
        StatusCode::OK,
        &page("1", "本文"),
    );
    assert!(matches!(
        run(&mut crawler(&pool, &base), "1").await,
        DetailOutcome::SaveFailed
    ));
    assert_eq!(record(&pool, "1").await.0.as_deref(), Some("もう読んだ"));
}

#[test]
fn each_block_element_ends_its_line() {
    for (note, text) in [
        ("前<div class=\"detailCompany\">会社</div>後", "前\n後"),
        ("<ul><li>一</li><li>二</li></ul>", "一\n二"),
        (
            "<details><summary>特典</summary>カード</details>",
            "特典\nカード",
        ),
        ("前<noscript><p>隠す</p></noscript>後", "前後"),
        ("前<iframe><p>隠す</p></iframe>後", "前後"),
        ("前<template><div>隠す</div></template>後", "前後"),
        ("前<template><script></script>隠す</template>後", "前後"),
        ("前<template><style>a{}</style>隠す</template>後", "前後"),
        ("前<template><template></template>隠す</template>後", "前後"),
        (
            "一<h3>二</h3>三<section>四</section>五",
            "一\n二\n三\n四\n五",
        ),
        (
            "<dl><dt>一</dt>二</dl><table><tr>三</tr>四</table>",
            "一\n二\n三\n四",
        ),
        ("一</div><div class=\"detailNote\">二つ目", "一"),
    ] {
        let detail = amnibus::product_page(&page("1", note)).unwrap();
        assert_eq!(detail.text, text, "{note}");
    }
    let elsewhere = page(
        "1",
        "本文<a property=\"og:url\" content=\"/products/detail/2\">x</a>",
    );
    assert_eq!(amnibus::product_page(&elsewhere).unwrap().product_id, "1");
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_worker_stopped_while_waiting_for_its_turn_has_not_tried(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    let mut crawler = crawler_with(&pool, &base, Duration::from_secs(30), 1_000);
    // robots.txt is read, and the page's turn is half a minute away.
    let waited = tokio::time::timeout(Duration::from_millis(500), run_detail(&mut crawler, "1"));
    assert!(waited.await.is_err());
    assert_eq!(asked(&world), ["/robots.txt"]);
    assert_eq!(record(&pool, "1").await, (None, 0, None));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_stop_that_comes_after_the_try_is_recorded_takes_it_back(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    set(
        &pool,
        "CREATE FUNCTION halt() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN UPDATE crawl_sites SET stopped_at = now(); RETURN NEW; END $$;
         CREATE TRIGGER halt AFTER INSERT ON crawl_runs
         FOR EACH ROW EXECUTE FUNCTION halt();",
    )
    .await;
    assert!(matches!(
        run(&mut crawler(&pool, &base), "1").await,
        DetailOutcome::FetchFailed
    ));
    assert_eq!(asked(&world), ["/robots.txt"]);
    assert_eq!(record(&pool, "1").await, (None, 0, None));
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_end_of_a_try_is_recorded(pool: PgPool) {
    let (_world, base) = serve().await;
    offer(&pool, "1", 0).await;
    run(&mut crawler(&pool, &base), "1").await;
    let run: (String, Option<String>, bool) =
        sqlx::query_as("SELECT product_id, outcome, finished_at IS NOT NULL FROM crawl_runs")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(run, ("1".to_owned(), Some("fetch_failed".to_owned()), true));
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_records_are_read_for_today_in_japan(pool: PgPool) {
    set(
        &pool,
        "UPDATE crawl_sites SET requests = 1000,
             day = (now() AT TIME ZONE 'Asia/Tokyo')::date - 1",
    )
    .await;
    let hour = || async {
        sqlx::query_scalar::<_, i32>(
            "SELECT EXTRACT(HOUR FROM now() AT TIME ZONE 'Asia/Tokyo')::int",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = hour().await;
    let read = read_waiting(&mut crawler(&pool, "http://127.0.0.1:9"))
        .await
        .unwrap();
    let after = hour().await;
    // Yesterday's requests don't count today.
    assert_eq!(read.day.requests, 0);
    assert!([before, after].contains(&i32::try_from(read.day.hour).unwrap()));
}

#[sqlx::test(migrations = "../../migrations")]
async fn among_products_saved_together_the_larger_id_is_newer(pool: PgPool) {
    arrivals_read(&pool).await;
    for id in ["9", "10", "8"] {
        offer(&pool, id, 0).await;
    }
    set(
        &pool,
        "UPDATE offers SET created_at = date_trunc('day', now())",
    )
    .await;
    assert_eq!(chosen(&pool).await.as_deref(), Some("10"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_product_put_back_is_tried_the_same_day(pool: PgPool) {
    arrivals_read(&pool).await;
    offer(&pool, "1", 0).await;
    offer(&pool, "2", 0).await;
    set(
        &pool,
        "UPDATE offers SET detail_tries = 5,
             detail_tried_on = (now() AT TIME ZONE 'Asia/Tokyo')::date;
         UPDATE offers SET detail_text = 'x' WHERE site_product_id = '2';",
    )
    .await;
    let db = Db::from_pool(pool.clone());
    assert_eq!(db.retry_details("amnibus").await.unwrap(), 1);
    assert_eq!(chosen(&pool).await.as_deref(), Some("1"));
    assert_eq!(record(&pool, "2").await.1, 5);
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_loop_reads_the_work_under_way_first(pool: PgPool) {
    let (world, base) = serve().await;
    arrivals_read(&pool).await;
    set(
        &pool,
        "INSERT INTO site_works (site, title_ids, title, next_page, cycle_started_at)
         VALUES ('amnibus', '7', '星', 1, NULL), ('amnibus', '8', '月', 2, now())",
    )
    .await;
    let mut crawler = crawler(&pool, &base);
    assert!(matches!(
        choose_next_page(&mut crawler, 1_000).await,
        NextPage::Work(Target::Work { page: 2, .. })
    ));
    crawl_next(&mut crawler).await.unwrap();
    assert_eq!(asked(&world), ["/robots.txt", "/products/title/8?page=2"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_stopped_shop_has_no_page_chosen(pool: PgPool) {
    offer(&pool, "1", 0).await;
    set(&pool, "UPDATE crawl_sites SET stopped_at = now()").await;
    let mut crawler = crawler(&pool, "http://127.0.0.1:9");
    assert!(matches!(
        choose_next_page(&mut crawler, 1_000).await,
        NextPage::Nothing
    ));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_try_is_counted_before_the_page_is_read(pool: PgPool) {
    offer(&pool, "1", 0).await;
    let _attempt = store::record_try(&pool, "amnibus", "1").await.unwrap();
    assert_eq!(record(&pool, "1").await, (None, 1, Some(0)));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_product_put_back_while_its_page_is_read_stays_put_back(pool: PgPool) {
    offer(&pool, "1", 0).await;
    set(&pool, "UPDATE offers SET detail_tries = 4").await;
    for asked in [true, false] {
        let attempt = store::record_try(&pool, "amnibus", "1").await.unwrap();
        set(&pool, "UPDATE offers SET detail_tries = 5").await;
        assert_eq!(store::retry_details(&pool, "amnibus").await.unwrap(), 1);
        store::record_try_end(&pool, attempt, "amnibus", "1", "fetch_failed", asked)
            .await
            .unwrap();
        let (_, tries, day) = record(&pool, "1").await;
        assert_eq!(tries, 0, "{asked}");
        // Asked for: the day stays cleared. Not asked for: the day before the try comes back.
        assert_eq!(day.is_none(), asked, "{asked}");
        set(
            &pool,
            "UPDATE offers SET detail_tries = 4, detail_tried_on = CURRENT_DATE - 3",
        )
        .await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn nothing_is_recorded_while_robots_txt_cannot_be_read(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    put(&world, "/robots.txt", StatusCode::INTERNAL_SERVER_ERROR, "");
    assert!(matches!(
        run(&mut crawler(&pool, &base), "1").await,
        DetailOutcome::FetchFailed
    ));
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM crawl_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runs, 0);
    assert_eq!(record(&pool, "1").await, (None, 0, None));
}

#[sqlx::test(migrations = "../../migrations")]
async fn failed_products_are_taken_newest_first_whatever_their_tries(pool: PgPool) {
    arrivals_read(&pool).await;
    offer(&pool, "1", 5).await;
    offer(&pool, "2", 0).await;
    set(
        &pool,
        "UPDATE offers SET detail_tries = CASE site_product_id WHEN '1' THEN 1 ELSE 3 END,
             detail_tried_on = (now() AT TIME ZONE 'Asia/Tokyo')::date - 1",
    )
    .await;
    assert_eq!(chosen(&pool).await.as_deref(), Some("2"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_work_visited_longest_ago_comes_first(pool: PgPool) {
    arrivals_read(&pool).await;
    set(
        &pool,
        "INSERT INTO site_works (site, title_ids, title, cycle_started_at)
         VALUES ('amnibus', '1', '星', now() - interval '2 days'),
                ('amnibus', '2', '月', now() - interval '3 days')",
    )
    .await;
    let mut crawler = crawler(&pool, "http://127.0.0.1:9");
    let NextPage::Work(Target::Work { title_ids, .. }) =
        choose_next_page(&mut crawler, 1_000).await
    else {
        panic!("no work was chosen");
    };
    assert_eq!(title_ids, "2");
}

#[test]
fn nothing_in_a_template_is_the_page() {
    let template = "<template><div class=\"detailNote\">ひな形</div>\
         <meta property=\"og:url\" content=\"/products/detail/2\"></template>";
    let html = page("1", "本文")
        .replace("<header>", &format!("{template}<header>"))
        .replace("</body>", &format!("{template}</body>"));
    let detail = amnibus::product_page(&html).unwrap();
    assert_eq!(
        (detail.product_id.as_str(), detail.text.as_str()),
        ("1", "本文")
    );
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_page_past_the_days_limit_is_not_a_try(pool: PgPool) {
    let (world, base) = serve().await;
    offer(&pool, "1", 0).await;
    // The one request of the day is robots.txt's.
    let mut crawler = crawler_with(&pool, &base, Duration::ZERO, 1);
    assert!(matches!(
        run(&mut crawler, "1").await,
        DetailOutcome::FetchFailed
    ));
    assert_eq!(asked(&world), ["/robots.txt"]);
    assert_eq!(record(&pool, "1").await, (None, 0, None));
}
