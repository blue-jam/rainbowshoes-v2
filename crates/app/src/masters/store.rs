//! The master tables in PostgreSQL.

use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use anyhow::{Context, ensure};
use rainbowshoes_domain::master::{Change, MasterKey};
use sqlx::{PgPool, Postgres, Transaction};

use super::{Entry, MAX_NAME_CHARS, Masters};
use crate::schedule::{Attempt, Commit, History};

/// Any constant: it names the lock that keeps two imports apart.
const IMPORT_LOCK: i64 = 0x5261_696e_626f_7773;
/// The most rows one statement writes, so that no statement's arrays grow with the masters.
const CHUNK: usize = 20_000;

/// An open transaction that holds the import lock, and the keys it read.
pub struct Loaded {
    transaction: Transaction<'static, Postgres>,
    pub works: Vec<MasterKey>,
    pub characters: Vec<MasterKey>,
    pub groups: Vec<MasterKey>,
}

/// Named row types: `query!`'s anonymous ones carry derives that the trust gate would list.
struct LatestRow {
    age: f64,
    committed: bool,
}

struct CommittedRow {
    age: f64,
    dump_version: Option<String>,
}

/// What is recorded about earlier imports.
pub async fn history(pool: &PgPool) -> sqlx::Result<History> {
    let latest = sqlx::query_as!(
        LatestRow,
        r#"SELECT EXTRACT(EPOCH FROM now() - COALESCE(finished_at, started_at))::float8 AS "age!",
                  committed
           FROM master_imports ORDER BY id DESC LIMIT 1"#
    )
    .fetch_optional(pool)
    .await?;
    let committed = sqlx::query_as!(
        CommittedRow,
        r#"SELECT EXTRACT(EPOCH FROM now() - finished_at)::float8 AS "age!", dump_version
           FROM master_imports WHERE committed ORDER BY finished_at DESC LIMIT 1"#
    )
    .fetch_optional(pool)
    .await?;
    let age = |seconds: f64| Duration::from_secs_f64(seconds.max(0.0));
    Ok(History {
        latest: latest.map(|row| Attempt {
            age: age(row.age),
            committed: row.committed,
        }),
        committed: committed.map(|row| Commit {
            age: age(row.age),
            dump_version: row.dump_version,
        }),
    })
}

/// Records that an import is starting, so that a restart doesn't download the dump again at once.
pub async fn record_start(pool: &PgPool) -> sqlx::Result<i64> {
    sqlx::query_scalar!("INSERT INTO master_imports DEFAULT VALUES RETURNING id")
        .fetch_one(pool)
        .await
}

pub async fn record_failure(pool: &PgPool, attempt: i64) -> sqlx::Result<()> {
    sqlx::query!(
        "UPDATE master_imports SET finished_at = now() WHERE id = $1",
        attempt
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn begin(pool: &PgPool) -> sqlx::Result<Loaded> {
    let mut transaction = connect(pool).await?;
    sqlx::query!("SELECT pg_advisory_xact_lock($1)", IMPORT_LOCK)
        .execute(&mut *transaction)
        .await?;
    // `query_as!` reads straight into the key type, so no anonymous row type is generated.
    let works = sqlx::query_as!(
        MasterKey,
        r#"SELECT '' AS "scope!", wikidata_id AS id FROM works"#
    )
    .fetch_all(&mut *transaction)
    .await?;
    let characters = sqlx::query_as!(
        MasterKey,
        "SELECT w.wikidata_id AS scope, c.normalized_name AS id
         FROM characters c JOIN works w ON w.id = c.work_id"
    )
    .fetch_all(&mut *transaction)
    .await?;
    let groups = sqlx::query_as!(
        MasterKey,
        "SELECT w.wikidata_id AS scope, g.normalized_name AS id
         FROM character_groups g JOIN works w ON w.id = g.work_id"
    )
    .fetch_all(&mut *transaction)
    .await?;
    Ok(Loaded {
        transaction,
        works,
        characters,
        groups,
    })
}

/// Opens the transaction, waiting out a short outage: the fetch before it took many minutes and
/// is lost if this fails.
async fn connect(pool: &PgPool) -> sqlx::Result<Transaction<'static, Postgres>> {
    for _ in 1..5 {
        match pool.begin().await {
            Ok(transaction) => return Ok(transaction),
            Err(error) => {
                tracing::warn!(%error, "Connecting to the database failed; trying again");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
    pool.begin().await
}

/// The rows to write, column by column.
#[derive(Default)]
struct Columns {
    scopes: Vec<String>,
    ids: Vec<String>,
    names: Vec<String>,
    urls: Vec<String>,
    family_names: Vec<Option<String>>,
    given_names: Vec<Option<String>>,
    readings: Vec<Option<String>>,
}

impl Columns {
    fn push(&mut self, key: &MasterKey, entry: &Entry) {
        self.scopes.push(key.scope.clone());
        self.ids.push(key.id.clone());
        self.names.push(entry.name.clone());
        self.urls.push(entry.source_url.clone());
        self.family_names.push(entry.family_name.clone());
        self.given_names.push(entry.given_name.clone());
        self.readings.push(entry.reading.clone());
    }
}

/// (scope, id, value): one alias, work link or member of the row with that key.
#[derive(Default)]
struct Links {
    scopes: Vec<String>,
    ids: Vec<String>,
    values: Vec<String>,
}

impl Links {
    fn extend(&mut self, entry: &Entry, values: &[String]) {
        for value in values {
            self.scopes.push(entry.scope.clone());
            self.ids.push(entry.id.clone());
            self.values.push(value.clone());
        }
    }
}

/// The rows of one kind: what the changes add and what they refresh, each filled in from the later
/// entries with the same key, and the links of every entry whose key is written.
struct Plan {
    inserts: Columns,
    updates: Columns,
    aliases: Links,
    works: Links,
    members: Links,
    related: Links,
}

fn plan(entries: &[Entry], existing: &[MasterKey], changes: &[Change]) -> Plan {
    let mut same_key: HashMap<(&str, &str), Vec<&Entry>> = HashMap::new();
    // An entry that can't be written adds nothing to another one either (IMPORT-4).
    let writable = |entry: &&Entry| (1..=MAX_NAME_CHARS).contains(&entry.name.chars().count());
    for entry in entries.iter().filter(writable) {
        same_key
            .entry((&entry.scope, &entry.id))
            .or_default()
            .push(entry);
    }
    let mut plan = Plan {
        inserts: Columns::default(),
        updates: Columns::default(),
        aliases: Links::default(),
        works: Links::default(),
        members: Links::default(),
        related: Links::default(),
    };
    for change in changes {
        let (item, row) = match *change {
            Change::Insert { item } => (item, None),
            Change::Update { row, item } => (item, Some(row)),
        };
        let mut merged = entries[item].clone();
        for other in &same_key[&(merged.scope.as_str(), merged.id.as_str())] {
            merged.family_name = merged.family_name.take().or(other.family_name.clone());
            merged.given_name = merged.given_name.take().or(other.given_name.clone());
            merged.reading = merged.reading.take().or(other.reading.clone());
            // Another source may list the written name as an alias.
            let written = &entries[item].name;
            let aliases: Vec<String> = other
                .aliases
                .iter()
                .filter(|alias| *alias != written)
                .cloned()
                .collect();
            plan.aliases.extend(other, &aliases);
            plan.works.extend(other, &other.works);
            plan.members.extend(other, &other.members);
            plan.related.extend(other, &other.related);
        }
        match row {
            None => plan.inserts.push(&entries[item].record().key, &merged),
            Some(row) => plan.updates.push(&existing[row], &merged),
        }
    }
    plan
}

/// The ranges that cover `length` rows, a chunk each.
fn chunks(length: usize) -> impl Iterator<Item = Range<usize>> {
    (0..length)
        .step_by(CHUNK)
        .map(move |start| start..length.min(start + CHUNK))
}

/// Writes the planned changes in the transaction and commits. Nothing is ever deleted. `attempt`
/// is marked as committed in the same transaction.
pub async fn save(
    loaded: Loaded,
    masters: &Masters,
    works: &[Change],
    characters: &[Change],
    groups: &[Change],
    attempt: Option<i64>,
) -> anyhow::Result<()> {
    let mut transaction = loaded.transaction;
    // An error here drops the transaction, which rolls it back.
    async {
        // One kind at a time: a plan holds a copy of everything it writes.
        {
            let plan = plan(&masters.works, &loaded.works, works);
            log_writing("works", &plan);
            save_works(&mut transaction, &plan).await?;
        }
        {
            let plan = plan(&masters.characters, &loaded.characters, characters);
            log_writing("characters", &plan);
            save_characters(&mut transaction, &plan).await?;
        }
        {
            let plan = plan(&masters.groups, &loaded.groups, groups);
            log_writing("groups", &plan);
            save_groups(&mut transaction, &plan).await?;
        }
        if let Some(attempt) = attempt {
            let done = sqlx::query!(
                "UPDATE master_imports
                 SET finished_at = clock_timestamp(), committed = true, dump_version = $2
                 WHERE id = $1",
                attempt,
                masters.dump_version.as_deref(),
            )
            .execute(&mut *transaction)
            .await?;
            all_written(done.rows_affected(), 1)?;
        }
        anyhow::Ok(())
    }
    .await
    .context("nothing was saved")?;
    // A lost answer to COMMIT leaves open whether the server committed.
    transaction
        .commit()
        .await
        .context("the commit was not confirmed")?;
    Ok(())
}

fn log_writing(kind: &str, plan: &Plan) {
    tracing::info!(
        kind,
        new = plan.inserts.ids.len(),
        updated = plan.updates.ids.len(),
        "Writing masters"
    );
}

/// Each listed row must be written: a statement that skips one would report a false success.
fn all_written(written: u64, listed: usize) -> anyhow::Result<()> {
    ensure!(
        usize::try_from(written) == Ok(listed),
        "wrote {written} of {listed} rows"
    );
    Ok(())
}

async fn save_works(
    transaction: &mut Transaction<'static, Postgres>,
    plan: &Plan,
) -> anyhow::Result<()> {
    let rows = &plan.inserts;
    for chunk in chunks(rows.ids.len()) {
        let done = sqlx::query!(
            "INSERT INTO works (wikidata_id, name, source_url)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[])",
            &rows.ids[chunk.clone()],
            &rows.names[chunk.clone()],
            &rows.urls[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
        all_written(done.rows_affected(), chunk.len())?;
    }
    let rows = &plan.updates;
    for chunk in chunks(rows.ids.len()) {
        let done = sqlx::query!(
            "UPDATE works w SET name = u.name, source_url = u.url, updated_at = now()
             FROM UNNEST($1::text[], $2::text[], $3::text[]) AS u(id, name, url)
             WHERE w.wikidata_id = u.id",
            &rows.ids[chunk.clone()],
            &rows.names[chunk.clone()],
            &rows.urls[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
        all_written(done.rows_affected(), chunk.len())?;
    }
    for chunk in chunks(plan.aliases.ids.len()) {
        sqlx::query!(
            "INSERT INTO work_nicknames (work_id, name)
             SELECT w.id, u.name
             FROM UNNEST($1::text[], $2::text[]) AS u(id, name)
             JOIN works w ON w.wikidata_id = u.id
             ON CONFLICT DO NOTHING",
            &plan.aliases.ids[chunk.clone()],
            &plan.aliases.values[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
    }
    for chunk in chunks(plan.related.ids.len()) {
        sqlx::query!(
            "INSERT INTO work_relations (work_id, related_work_id)
             SELECT LEAST(w.id, other.id), GREATEST(w.id, other.id)
             FROM UNNEST($1::text[], $2::text[]) AS u(id, related)
             JOIN works w ON w.wikidata_id = u.id
             JOIN works other ON other.wikidata_id = u.related
             WHERE w.id <> other.id
             ON CONFLICT DO NOTHING",
            &plan.related.ids[chunk.clone()],
            &plan.related.values[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}

async fn save_characters(
    transaction: &mut Transaction<'static, Postgres>,
    plan: &Plan,
) -> anyhow::Result<()> {
    let rows = &plan.inserts;
    for chunk in chunks(rows.ids.len()) {
        let done = sqlx::query!(
            "INSERT INTO characters
                 (work_id, normalized_name, name, family_name, given_name, reading, source_url)
             SELECT w.id, u.id, u.name, u.family_name, u.given_name, u.reading, u.url
             FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[],
                         $7::text[])
                  AS u(work, id, name, family_name, given_name, reading, url)
             JOIN works w ON w.wikidata_id = u.work",
            &rows.scopes[chunk.clone()],
            &rows.ids[chunk.clone()],
            &rows.names[chunk.clone()],
            &rows.family_names[chunk.clone()] as &[Option<String>],
            &rows.given_names[chunk.clone()] as &[Option<String>],
            &rows.readings[chunk.clone()] as &[Option<String>],
            &rows.urls[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
        all_written(done.rows_affected(), chunk.len())?;
    }
    let rows = &plan.updates;
    for chunk in chunks(rows.ids.len()) {
        let done = sqlx::query!(
            "UPDATE characters c SET
                 name = u.name,
                 family_name = COALESCE(u.family_name, c.family_name),
                 given_name = COALESCE(u.given_name, c.given_name),
                 reading = COALESCE(u.reading, c.reading),
                 source_url = u.url,
                 updated_at = now()
             FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[],
                         $7::text[])
                  AS u(work, id, name, family_name, given_name, reading, url),
                  works w
             WHERE w.wikidata_id = u.work AND c.work_id = w.id AND c.normalized_name = u.id",
            &rows.scopes[chunk.clone()],
            &rows.ids[chunk.clone()],
            &rows.names[chunk.clone()],
            &rows.family_names[chunk.clone()] as &[Option<String>],
            &rows.given_names[chunk.clone()] as &[Option<String>],
            &rows.readings[chunk.clone()] as &[Option<String>],
            &rows.urls[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
        all_written(done.rows_affected(), chunk.len())?;
    }
    for chunk in chunks(plan.aliases.ids.len()) {
        sqlx::query!(
            "INSERT INTO character_aliases (character_id, name)
             SELECT c.id, u.value
             FROM UNNEST($1::text[], $2::text[], $3::text[]) AS u(work, id, value)
             JOIN works w ON w.wikidata_id = u.work
             JOIN characters c ON c.work_id = w.id AND c.normalized_name = u.id
             ON CONFLICT DO NOTHING",
            &plan.aliases.scopes[chunk.clone()],
            &plan.aliases.ids[chunk.clone()],
            &plan.aliases.values[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
    }
    for chunk in chunks(plan.works.ids.len()) {
        sqlx::query!(
            "INSERT INTO character_works (character_id, work_id)
             SELECT c.id, other.id
             FROM UNNEST($1::text[], $2::text[], $3::text[]) AS u(work, id, value)
             JOIN works w ON w.wikidata_id = u.work
             JOIN characters c ON c.work_id = w.id AND c.normalized_name = u.id
             JOIN works other ON other.wikidata_id = u.value
             ON CONFLICT DO NOTHING",
            &plan.works.scopes[chunk.clone()],
            &plan.works.ids[chunk.clone()],
            &plan.works.values[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}

async fn save_groups(
    transaction: &mut Transaction<'static, Postgres>,
    plan: &Plan,
) -> anyhow::Result<()> {
    let rows = &plan.inserts;
    for chunk in chunks(rows.ids.len()) {
        let done = sqlx::query!(
            "INSERT INTO character_groups (work_id, normalized_name, name, source_url)
             SELECT w.id, u.id, u.name, u.url
             FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[]) AS u(work, id, name, url)
             JOIN works w ON w.wikidata_id = u.work",
            &rows.scopes[chunk.clone()],
            &rows.ids[chunk.clone()],
            &rows.names[chunk.clone()],
            &rows.urls[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
        all_written(done.rows_affected(), chunk.len())?;
    }
    let rows = &plan.updates;
    for chunk in chunks(rows.ids.len()) {
        let done = sqlx::query!(
            "UPDATE character_groups g SET name = u.name, source_url = u.url, updated_at = now()
             FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[]) AS u(work, id, name, url),
                  works w
             WHERE w.wikidata_id = u.work AND g.work_id = w.id AND g.normalized_name = u.id",
            &rows.scopes[chunk.clone()],
            &rows.ids[chunk.clone()],
            &rows.names[chunk.clone()],
            &rows.urls[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
        all_written(done.rows_affected(), chunk.len())?;
    }
    for chunk in chunks(plan.members.ids.len()) {
        sqlx::query!(
            "INSERT INTO group_members (group_id, character_id)
             SELECT g.id, c.id
             FROM UNNEST($1::text[], $2::text[], $3::text[]) AS u(work, id, value)
             JOIN works w ON w.wikidata_id = u.work
             JOIN character_groups g ON g.work_id = w.id AND g.normalized_name = u.id
             JOIN characters c ON c.work_id = w.id AND c.normalized_name = u.value
             ON CONFLICT DO NOTHING",
            &plan.members.scopes[chunk.clone()],
            &plan.members.ids[chunk.clone()],
            &plan.members.values[chunk.clone()],
        )
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unwritable_entry_adds_nothing_to_a_writable_one() {
        let entry = |name: &str, alias: &str| Entry {
            id: "Q1".to_owned(),
            name: name.to_owned(),
            aliases: vec![alias.to_owned()],
            ..Entry::default()
        };
        let too_long = Entry {
            reading: Some("ながい".to_owned()),
            ..entry(&"a".repeat(201), "捨てる別名")
        };
        let entries = [too_long, entry("星", "ほし"), entry("星 ", "星")];
        let plan = plan(&entries, &[], &[Change::Insert { item: 1 }]);
        assert_eq!(plan.inserts.readings, [None]);
        assert_eq!(plan.aliases.values, ["ほし"]);
    }

    #[test]
    fn chunks_cover_every_row_once() {
        assert_eq!(chunks(0).count(), 0);
        let covered: Vec<usize> = chunks(CHUNK * 2 + 1).flatten().collect();
        assert_eq!(covered, (0..CHUNK * 2 + 1).collect::<Vec<_>>());
        assert_eq!(chunks(CHUNK * 2 + 1).map(|c| c.len()).max(), Some(CHUNK));
    }

    #[test]
    fn a_skipped_row_is_an_error() {
        assert!(all_written(2, 2).is_ok());
        assert!(all_written(1, 2).is_err());
    }
}
