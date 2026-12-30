//! The crawler's tables in PostgreSQL.

use std::time::Duration;

use anyhow::ensure;
use rainbowshoes_domain::master::{Change, MasterKey, Record};
use rainbowshoes_domain::sale_status::SaleStatus;
use sqlx::{PgPool, Postgres, Transaction};

use super::amnibus::{PAGE_SIZE, product_url};
use super::{Item, Listing, SiteWork, Target};
use crate::detail::Waiting;
use rainbowshoes_domain::detail::ShopDay;

/// Any constant: it names the lock that keeps two saves of a crawl apart.
const CRAWL_LOCK: i64 = 0x5261_696e_6372_6177;
/// The new arrivals are read this often.
const ARRIVALS_EVERY: Duration = Duration::from_secs(60 * 60);
/// The shortest time between two visits of the listing of one work.
const WORK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// The most pages of one work that a visit reads, so that no listing keeps the others waiting.
const MOST_PAGES: u32 = 100;
/// A product whose page couldn't be read this many times is left alone.
const MOST_TRIES: i32 = 5;

/// Whether a request may be sent now.
#[derive(Debug, PartialEq, Eq)]
pub enum Claim {
    Go,
    Wait(Duration),
    Stopped,
    Spent,
}

/// Named row types: `query!`'s anonymous ones carry derives that the trust gate would list.
struct StateRow {
    stopped: bool,
    spent: bool,
    wait: f64,
}

struct TodayRow {
    stopped: bool,
    requests: i32,
    hour: i32,
}

struct WorkRow {
    title_ids: String,
    title: String,
    next_page: i32,
}

/// Why a turn can't be taken now, or how long until it can.
async fn state(pool: &PgPool, site: &str, limit: i32) -> sqlx::Result<StateRow> {
    sqlx::query_as!(
        StateRow,
        r#"SELECT stopped_at IS NOT NULL AS "stopped!",
                  COALESCE(day = (now() AT TIME ZONE 'Asia/Tokyo')::date AND requests >= $2, false)
                      AS "spent!",
                  EXTRACT(EPOCH FROM next_request_at - clock_timestamp())::float8 AS "wait!"
           FROM crawl_sites WHERE site = $1"#,
        site,
        limit,
    )
    .fetch_one(pool)
    .await
}

/// Takes the turn to send one request, and counts it. The turn is held for `hold`.
pub async fn claim(pool: &PgPool, site: &str, hold: Duration, limit: i32) -> sqlx::Result<Claim> {
    let taken = sqlx::query!(
        "UPDATE crawl_sites
         SET next_request_at = clock_timestamp() + make_interval(secs => $2),
             requests = CASE WHEN day = (now() AT TIME ZONE 'Asia/Tokyo')::date
                             THEN requests + 1 ELSE 1 END,
             day = (now() AT TIME ZONE 'Asia/Tokyo')::date
         WHERE site = $1 AND stopped_at IS NULL AND next_request_at <= clock_timestamp()
           AND CASE WHEN day = (now() AT TIME ZONE 'Asia/Tokyo')::date
                    THEN requests ELSE 0 END < $3",
        site,
        hold.as_secs_f64(),
        limit,
    )
    .execute(pool)
    .await?;
    if taken.rows_affected() == 1 {
        return Ok(Claim::Go);
    }
    let state = state(pool, site, limit).await?;
    Ok(if state.stopped {
        Claim::Stopped
    } else if state.spent {
        Claim::Spent
    } else {
        // A turn held for a request under way is given back early: ask again within a second.
        Claim::Wait(Duration::from_secs_f64(state.wait.clamp(0.01, 1.0)))
    })
}

/// No request before `rest` from now.
pub async fn rest(pool: &PgPool, site: &str, rest: Duration) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE crawl_sites SET next_request_at = clock_timestamp() + make_interval(secs => $2)
         WHERE site = $1",
        site,
        rest.as_secs_f64(),
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn stop(pool: &PgPool, site: &str, reason: &str) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE crawl_sites SET stopped_at = now(), stopped_reason = $2 WHERE site = $1",
        site,
        reason,
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Lets a stopped crawl run again. Returns whether it was stopped.
pub async fn resume(pool: &PgPool, site: &str) -> sqlx::Result<bool> {
    let done = sqlx::query!(
        "UPDATE crawl_sites SET stopped_at = NULL, stopped_reason = NULL
         WHERE site = $1 AND stopped_at IS NOT NULL",
        site,
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// What waits to be read, as the records say now.
pub async fn waiting(pool: &PgPool, site: &str) -> sqlx::Result<Waiting> {
    let today = sqlx::query_as!(
        TodayRow,
        r#"SELECT stopped_at IS NOT NULL AS "stopped!",
                  CASE WHEN day = (now() AT TIME ZONE 'Asia/Tokyo')::date
                       THEN requests ELSE 0 END AS "requests!",
                  EXTRACT(HOUR FROM now() AT TIME ZONE 'Asia/Tokyo')::int AS "hour!"
           FROM crawl_sites WHERE site = $1"#,
        site,
    )
    .fetch_one(pool)
    .await?;
    let arrivals_read = sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM crawl_runs
               WHERE site = $1 AND title_ids IS NULL AND product_id IS NULL
                 AND started_at > now() - make_interval(secs => $2)
           ) AS "read!""#,
        site,
        ARRIVALS_EVERY.as_secs_f64(),
    )
    .fetch_one(pool)
    .await?;
    // The untried ones first, then the newest; the shop's IDs are numbers, so a longer one is
    // newer among those saved together.
    let detail = sqlx::query_scalar!(
        "SELECT site_product_id FROM offers
         WHERE site = $1 AND detail_text IS NULL AND detail_tries < $2
           AND (detail_tried_on IS NULL
                OR detail_tried_on < (now() AT TIME ZONE 'Asia/Tokyo')::date)
         ORDER BY detail_tries > 0, created_at DESC,
                  length(site_product_id) DESC, site_product_id DESC
         LIMIT 1",
        site,
        MOST_TRIES,
    )
    .fetch_optional(pool)
    .await?;
    // A visit under way is finished first.
    let work = sqlx::query_as!(
        WorkRow,
        "SELECT title_ids, title, next_page FROM site_works
         WHERE site = $1
           AND (next_page > 1 OR cycle_started_at IS NULL
                OR cycle_started_at <= now() - make_interval(secs => $2))
         ORDER BY next_page > 1 DESC, cycle_started_at NULLS FIRST, title_ids
         LIMIT 1",
        site,
        WORK_EVERY.as_secs_f64(),
    )
    .fetch_optional(pool)
    .await?;
    Ok(Waiting {
        day: ShopDay {
            stopped: today.stopped,
            // Neither is ever negative.
            requests: today.requests.unsigned_abs(),
            hour: today.hour.unsigned_abs(),
            arrivals_due: !arrivals_read,
        },
        detail,
        work: work.map(|work| Target::Work {
            title_ids: work.title_ids,
            title: work.title,
            page: u32::try_from(work.next_page).unwrap_or(1),
        }),
    })
}

/// A try at a product's page, recorded before anything is asked of the shop.
pub struct Try {
    run: i64,
    /// The day of the try before this one, to put back if the page isn't asked for.
    tried_before: Option<String>,
}

/// Counts the try and its day, and starts the run.
pub async fn record_try(pool: &PgPool, site: &str, product_id: &str) -> sqlx::Result<Try> {
    let mut transaction = pool.begin().await?;
    let tried_before = sqlx::query_scalar!(
        r#"WITH before AS (
               SELECT id, detail_tried_on FROM offers
               WHERE site = $1 AND site_product_id = $2 FOR UPDATE
           )
           UPDATE offers o
           SET detail_tries = o.detail_tries + 1,
               detail_tried_on = (now() AT TIME ZONE 'Asia/Tokyo')::date
           FROM before WHERE o.id = before.id
           RETURNING before.detail_tried_on::text"#,
        site,
        product_id,
    )
    .fetch_one(&mut *transaction)
    .await?;
    let run = sqlx::query_scalar!(
        "INSERT INTO crawl_runs (site, page, product_id) VALUES ($1, 1, $2) RETURNING id",
        site,
        product_id,
    )
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(Try { run, tried_before })
}

/// Records how the reading ended. A page that was asked for keeps its try, and its day is set
/// again, since the turn may have come after midnight; otherwise the try and the day are both
/// taken back.
pub async fn record_try_end(
    pool: &PgPool,
    attempt: Try,
    site: &str,
    product_id: &str,
    outcome: &str,
    asked: bool,
) -> sqlx::Result<()> {
    let mut transaction = pool.begin().await?;
    sqlx::query!(
        "UPDATE crawl_runs SET finished_at = clock_timestamp(), outcome = $2 WHERE id = $1",
        attempt.run,
        outcome,
    )
    .execute(&mut *transaction)
    .await?;
    if asked {
        // A product put back while its page was read stays put back.
        sqlx::query!(
            "UPDATE offers SET detail_tried_on = (now() AT TIME ZONE 'Asia/Tokyo')::date
             WHERE site = $1 AND site_product_id = $2 AND detail_tries > 0",
            site,
            product_id,
        )
        .execute(&mut *transaction)
        .await?;
    } else {
        sqlx::query!(
            "UPDATE offers SET detail_tries = GREATEST(detail_tries - 1, 0),
                               detail_tried_on = $3::text::date
             WHERE site = $1 AND site_product_id = $2",
            site,
            product_id,
            attempt.tried_before,
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await
}

/// Writes the text to the offer of this product that has none yet. Whether it was written.
pub async fn save_detail(
    pool: &PgPool,
    site: &str,
    product_id: &str,
    text: &str,
) -> sqlx::Result<bool> {
    let done = sqlx::query!(
        "UPDATE offers SET detail_text = $3
         WHERE site = $1 AND site_product_id = $2 AND detail_text IS NULL",
        site,
        product_id,
        text,
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Lets the products that were given up be tried again. Returns how many.
pub async fn retry_details(pool: &PgPool, site: &str) -> sqlx::Result<u64> {
    let done = sqlx::query!(
        "UPDATE offers SET detail_tries = 0, detail_tried_on = NULL
         WHERE site = $1 AND detail_text IS NULL AND detail_tries >= $2",
        site,
        MOST_TRIES,
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// How long until a request could be sent, taking no turn. `None` when none can be sent: the
/// crawl is stopped or today's requests are used up.
pub async fn due_in(pool: &PgPool, site: &str, limit: i32) -> sqlx::Result<Option<Duration>> {
    let state = state(pool, site, limit).await?;
    Ok((!state.stopped && !state.spent).then(|| Duration::from_secs_f64(state.wait.max(0.0))))
}

/// Records that a page is about to be read.
pub async fn record_start(pool: &PgPool, site: &str, target: &Target) -> sqlx::Result<i64> {
    let (title_ids, page) = match target {
        Target::NewArrivals => (None, 1),
        Target::Work {
            title_ids, page, ..
        } => (Some(title_ids.as_str()), i32::try_from(*page).unwrap_or(1)),
    };
    sqlx::query_scalar!(
        "INSERT INTO crawl_runs (site, title_ids, page) VALUES ($1, $2, $3) RETURNING id",
        site,
        title_ids,
        page,
    )
    .fetch_one(pool)
    .await
}

/// Records how a run ended, and which page of the work comes next: the next one while there are
/// more products and the page was read, the first one (tomorrow) otherwise. A visit that fails is
/// not tried again until the next day. `read` is `None` when the run never asked for
/// the page, which leaves the work as it was.
pub async fn record_finish(
    pool: &PgPool,
    run: i64,
    site: &str,
    target: &Target,
    outcome: &str,
    listing: Option<(usize, Option<u32>)>,
    read: Option<bool>,
) -> sqlx::Result<()> {
    let mut transaction = pool.begin().await?;
    let items = listing.map(|(items, _)| i32::try_from(items).unwrap_or(i32::MAX));
    sqlx::query!(
        "UPDATE crawl_runs SET finished_at = clock_timestamp(), outcome = $2, items = $3
         WHERE id = $1",
        run,
        outcome,
        items,
    )
    .execute(&mut *transaction)
    .await?;
    if let Target::Work {
        title_ids, page, ..
    } = target
        && let Some(read) = read
    {
        // The first page starts the visit.
        if *page == 1 {
            sqlx::query!(
                "UPDATE site_works
                 SET cycle_started_at = (SELECT started_at FROM crawl_runs WHERE id = $3)
                 WHERE site = $1 AND title_ids = $2",
                site,
                title_ids,
                run,
            )
            .execute(&mut *transaction)
            .await?;
        }
        let total = listing.and_then(|(_, total)| total).unwrap_or(0);
        let more = read && total > page.saturating_mul(PAGE_SIZE) && *page < MOST_PAGES;
        let next = if more { page.saturating_add(1) } else { 1 };
        sqlx::query!(
            "UPDATE site_works SET next_page = $3 WHERE site = $1 AND title_ids = $2",
            site,
            title_ids,
            i32::try_from(next).unwrap_or(1),
        )
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await
}

/// An open transaction, and the site's offers and the work names it saw.
pub struct Loaded {
    transaction: Transaction<'static, Postgres>,
    pub offers: Vec<MasterKey>,
    pub names: Vec<Record>,
}

struct NameRow {
    id: String,
    name: String,
}

pub async fn begin(pool: &PgPool, site: &str) -> sqlx::Result<Loaded> {
    let mut transaction = pool.begin().await?;
    sqlx::query!("SELECT pg_advisory_xact_lock($1)", CRAWL_LOCK)
        .execute(&mut *transaction)
        .await?;
    let offers = sqlx::query_as!(
        MasterKey,
        "SELECT site AS scope, site_product_id AS id FROM offers WHERE site = $1",
        site,
    )
    .fetch_all(&mut *transaction)
    .await?;
    let names = sqlx::query_as!(
        NameRow,
        r#"SELECT wikidata_id AS "id!", name AS "name!" FROM works
           UNION ALL
           SELECT w.wikidata_id, n.name FROM work_nicknames n JOIN works w ON w.id = n.work_id"#,
    )
    .fetch_all(&mut *transaction)
    .await?;
    let names = names
        .into_iter()
        .map(|row| Record {
            key: MasterKey {
                scope: String::new(),
                id: row.id,
            },
            name: row.name,
        })
        .collect();
    Ok(Loaded {
        transaction,
        offers,
        names,
    })
}

fn status_name(status: SaleStatus) -> &'static str {
    match status {
        SaleStatus::OnSale => "on_sale",
        SaleStatus::AcceptingReservations => "accepting_reservations",
        SaleStatus::ComingSoon => "coming_soon",
        SaleStatus::OutOfStock => "out_of_stock",
        SaleStatus::ReservationsClosed => "reservations_closed",
        SaleStatus::EndOfSale => "end_of_sale",
        SaleStatus::Unknown => "unknown",
    }
}

/// Writes the planned changes in the transaction and commits. Nothing is ever deleted.
pub async fn save(
    loaded: Loaded,
    site: &str,
    listing: &Listing,
    changes: &[Change],
    statuses: &[SaleStatus],
    works: &[Option<String>],
) -> anyhow::Result<()> {
    let mut transaction = loaded.transaction;
    let new = changes
        .iter()
        .filter(|change| matches!(change, Change::Insert { .. }))
        .count();
    let unknown = changes
        .iter()
        .filter(|change| {
            let (Change::Insert { item } | Change::Update { item, .. }) = **change;
            matches!(statuses[item], SaleStatus::Unknown)
        })
        .count();
    let unpriced = changes
        .iter()
        .filter(|change| {
            let (Change::Insert { item } | Change::Update { item, .. }) = **change;
            listing.items[item].price.is_none()
        })
        .count();
    tracing::info!(
        site,
        new,
        updated = changes.len() - new,
        unknown_status = unknown,
        without_price = unpriced,
        // Without an ID, with a name that doesn't fit, or listed twice.
        not_written = listing.items.len() - changes.len(),
        "Writing offers"
    );
    // An error drops the transaction, which rolls it back.
    for change in changes {
        match *change {
            Change::Insert { item } => {
                let offer = &listing.items[item];
                insert(&mut transaction, site, offer, statuses[item], &works[item]).await?;
            }
            Change::Update { row, item } => {
                let offer = &listing.items[item];
                let key = &loaded.offers[row];
                update(&mut transaction, key, offer, statuses[item], &works[item]).await?;
            }
        }
    }
    save_site_works(&mut transaction, site, listing).await?;
    // A lost answer to COMMIT leaves open whether the server committed.
    transaction.commit().await?;
    Ok(())
}

async fn insert(
    transaction: &mut Transaction<'static, Postgres>,
    site: &str,
    item: &Item,
    status: SaleStatus,
    work: &Option<String>,
) -> anyhow::Result<()> {
    let product = sqlx::query_scalar!(
        "INSERT INTO products (name, work_id)
         VALUES ($1, (SELECT id FROM works WHERE wikidata_id = $2))
         RETURNING id::text",
        item.name,
        work.as_deref(),
    )
    .fetch_one(&mut **transaction)
    .await?;
    let done = sqlx::query!(
        "INSERT INTO offers (product_id, site, site_product_id, url, price, status)
         VALUES ($1::text::uuid, $2, $3, $4, $5, $6)",
        product,
        site,
        item.id,
        product_url(&item.id),
        item.price,
        status_name(status),
    )
    .execute(&mut **transaction)
    .await?;
    ensure!(done.rows_affected() == 1, "an offer was not written");
    Ok(())
}

/// The first-registered time is left alone, and so is a work the product already has when this
/// page names none.
async fn update(
    transaction: &mut Transaction<'static, Postgres>,
    key: &MasterKey,
    item: &Item,
    status: SaleStatus,
    work: &Option<String>,
) -> anyhow::Result<()> {
    let done = sqlx::query!(
        "WITH offer AS (
             UPDATE offers SET url = $3, price = $4, status = $5,
                               updated_at = now()
             WHERE site = $1 AND site_product_id = $2
             RETURNING product_id
         )
         UPDATE products p
         SET name = $6,
             work_id = COALESCE((SELECT id FROM works WHERE wikidata_id = $7), p.work_id),
             updated_at = now()
         FROM offer WHERE p.id = offer.product_id",
        key.scope,
        key.id,
        product_url(&key.id),
        item.price,
        status_name(status),
        item.name,
        work.as_deref(),
    )
    .execute(&mut **transaction)
    .await?;
    ensure!(done.rows_affected() == 1, "an offer was not updated");
    Ok(())
}

/// The work listings the page names, each to be visited from now on.
async fn save_site_works(
    transaction: &mut Transaction<'static, Postgres>,
    site: &str,
    listing: &Listing,
) -> anyhow::Result<()> {
    for SiteWork { title_ids, title } in listing.items.iter().filter_map(|item| item.work.as_ref())
    {
        sqlx::query!(
            "INSERT INTO site_works (site, title_ids, title) VALUES ($1, $2, $3)
             ON CONFLICT (site, title_ids) DO UPDATE SET title = excluded.title",
            site,
            title_ids,
            title,
        )
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}
