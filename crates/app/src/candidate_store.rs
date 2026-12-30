//! The candidates' tables in PostgreSQL.

use std::collections::HashSet;

use rainbowshoes_domain::candidate::{
    Candidate, CandidateChange, Field, Hit, Member, StoredCandidate, TermKind,
};
use sqlx::{PgPool, Postgres, Transaction};

use crate::matching::Name;

/// What is read about one product, all from one snapshot.
pub struct Loaded {
    pub name: String,
    pub detail: Option<String>,
    pub made_from: String,
    pub stored: Vec<StoredCandidate>,
    pub scope: Scope,
}

/// Where to look for names.
pub enum Scope {
    /// The product's work and the works related to it.
    Works {
        names: Vec<Name>,
        members: Vec<Member>,
        work_names: Vec<String>,
    },
    /// Every character's full name.
    Everything(Everyone),
}

pub enum Everyone {
    /// The names read before are still current.
    Unchanged,
    Read {
        /// The import that committed last. `None` before the first.
        import: Option<i64>,
        names: Vec<Name>,
    },
}

/// Named row types: `query!`'s anonymous ones carry derives that the trust gate would list.
struct ProductRow {
    name: String,
    work_id: Option<String>,
    detail: Option<String>,
    made_from: String,
}

struct NameRow {
    kind: String,
    subject: String,
    term: String,
}

/// Reads what the product's candidates are made from. `known` is the import whose names of every
/// character the caller already has.
pub async fn load(
    pool: &PgPool,
    product_id: &str,
    rules: i32,
    known: Option<i64>,
) -> sqlx::Result<Loaded> {
    let mut snapshot = pool
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await?;
    // The text is the one `candidate_source` reads.
    let product = sqlx::query_as!(
        ProductRow,
        r#"SELECT p.name, p.work_id::text AS work_id,
                  (SELECT o.detail_text FROM offers o
                   WHERE o.product_id = p.id AND o.detail_text IS NOT NULL
                   ORDER BY o.created_at, o.id LIMIT 1) AS detail,
                  candidate_source(p.id, $2) AS "made_from!"
           FROM products p WHERE p.id = $1::text::uuid"#,
        product_id,
        rules,
    )
    .fetch_one(&mut *snapshot)
    .await?;
    let stored = read_stored(&mut snapshot, product_id).await?;
    let scope = match product.work_id {
        Some(work) => load_works(&mut snapshot, &work).await?,
        None => Scope::Everything(load_everyone(&mut snapshot, known).await?),
    };
    snapshot.commit().await?;
    Ok(Loaded {
        name: product.name,
        detail: product.detail,
        made_from: product.made_from,
        stored,
        scope,
    })
}

async fn read_stored(
    transaction: &mut Transaction<'static, Postgres>,
    product_id: &str,
) -> sqlx::Result<Vec<StoredCandidate>> {
    sqlx::query_as!(
        StoredCandidate,
        r#"SELECT false AS "group!", character_id::text AS "subject!",
                  judgement IS NOT NULL AS "judged!"
           FROM product_characters WHERE product_id = $1::text::uuid
           UNION ALL
           SELECT true, group_id::text, judgement IS NOT NULL
           FROM product_groups WHERE product_id = $1::text::uuid"#,
        product_id,
    )
    .fetch_all(&mut **transaction)
    .await
}

/// The names of the work and of the works one relation away.
async fn load_works(
    snapshot: &mut Transaction<'static, Postgres>,
    work: &str,
) -> sqlx::Result<Scope> {
    let works = sqlx::query_scalar!(
        r#"SELECT $1 AS "id!"
           UNION
           SELECT (CASE WHEN work_id = $1::text::uuid THEN related_work_id ELSE work_id END)::text
           FROM work_relations
           WHERE work_id = $1::text::uuid OR related_work_id = $1::text::uuid"#,
        work,
    )
    .fetch_all(&mut **snapshot)
    .await?;
    let names = sqlx::query_as!(
        NameRow,
        r#"WITH in_scope AS (
               SELECT id FROM characters WHERE work_id = ANY($1::text[]::uuid[])
               UNION
               SELECT character_id FROM character_works WHERE work_id = ANY($1::text[]::uuid[])
           ), known AS (
               SELECT c.* FROM characters c JOIN in_scope USING (id)
           )
           SELECT 'full_name' AS "kind!", id::text AS "subject!", name AS "term!" FROM known
           UNION ALL
           SELECT 'given_name', id::text, given_name FROM known WHERE given_name IS NOT NULL
           UNION ALL
           SELECT 'family_name', id::text, family_name FROM known WHERE family_name IS NOT NULL
           UNION ALL
           SELECT 'alias', a.character_id::text, a.name
           FROM character_aliases a JOIN in_scope ON in_scope.id = a.character_id
           UNION ALL
           SELECT 'group', id::text, name FROM character_groups
           WHERE work_id = ANY($1::text[]::uuid[])"#,
        &works,
    )
    .fetch_all(&mut **snapshot)
    .await?;
    let members = sqlx::query_as!(
        Member,
        r#"SELECT m.group_id::text AS "group!", m.character_id::text AS "character!"
           FROM group_members m JOIN character_groups g ON g.id = m.group_id
           WHERE g.work_id = ANY($1::text[]::uuid[])"#,
        &works,
    )
    .fetch_all(&mut **snapshot)
    .await?;
    let work_names = sqlx::query_scalar!(
        r#"SELECT name AS "name!" FROM works WHERE id = ANY($1::text[]::uuid[])
           UNION
           SELECT name FROM work_nicknames WHERE work_id = ANY($1::text[]::uuid[])"#,
        &works,
    )
    .fetch_all(&mut **snapshot)
    .await?;
    let names = names
        .into_iter()
        .map(|row| {
            Ok(Name {
                kind: kind_named(&row.kind)?,
                term: row.term,
                subject: row.subject,
            })
        })
        .collect::<sqlx::Result<_>>()?;
    Ok(Scope::Works {
        names,
        members,
        work_names,
    })
}

/// Every character's full name, unless the caller has them. Only an import changes names.
async fn load_everyone(
    snapshot: &mut Transaction<'static, Postgres>,
    known: Option<i64>,
) -> sqlx::Result<Everyone> {
    let import = sqlx::query_scalar!(
        "SELECT id FROM master_imports WHERE committed ORDER BY finished_at DESC, id DESC LIMIT 1"
    )
    .fetch_optional(&mut **snapshot)
    .await?;
    if import.is_some() && import == known {
        return Ok(Everyone::Unchanged);
    }
    let names = sqlx::query_as!(
        NameRow,
        r#"SELECT 'full_name' AS "kind!", id::text AS "subject!", name AS term FROM characters"#
    )
    .fetch_all(&mut **snapshot)
    .await?;
    let names = names
        .into_iter()
        .map(|row| Name {
            term: row.term,
            kind: TermKind::FullName,
            subject: row.subject,
        })
        .collect();
    Ok(Everyone::Read { import, names })
}

fn kind_named(kind: &str) -> sqlx::Result<TermKind> {
    match kind {
        "full_name" => Ok(TermKind::FullName),
        "alias" => Ok(TermKind::Alias),
        "given_name" => Ok(TermKind::GivenName),
        "family_name" => Ok(TermKind::FamilyName),
        "group" => Ok(TermKind::Group),
        other => Err(sqlx::Error::Decode(
            format!("no kind of name is {other}").into(),
        )),
    }
}

fn name_of_kind(kind: TermKind) -> &'static str {
    match kind {
        TermKind::FullName => "full_name",
        TermKind::Alias => "alias",
        TermKind::GivenName => "given_name",
        TermKind::FamilyName => "family_name",
        TermKind::Group => "group",
    }
}

fn name_of_field(field: Field) -> &'static str {
    match field {
        Field::ProductName => "product_name",
        Field::Detail => "detail",
    }
}

/// The rows of one table to write, column by column.
#[derive(Default)]
struct Rows {
    subjects: Vec<String>,
    terms: Vec<String>,
    kinds: Vec<String>,
    fields: Vec<String>,
}

impl Rows {
    fn push(&mut self, candidate: &Candidate, hits: &[Hit]) {
        let hit = &hits[candidate.hit];
        self.subjects.push(candidate.subject.clone());
        self.terms.push(hit.term.clone());
        self.kinds.push(name_of_kind(hit.kind).to_owned());
        self.fields.push(name_of_field(hit.span.field).to_owned());
    }
}

/// The changes of one table.
#[derive(Default)]
struct Plan {
    inserts: Rows,
    updates: Rows,
    deletes: Vec<String>,
}

/// Writes the changes and what the candidates were made from, in one transaction. A row that a
/// person added or judged since the load is left alone. An error, with nothing written, if another
/// making of this product's candidates was saved since the load.
pub async fn save(
    pool: &PgPool,
    product_id: &str,
    made_from: &str,
    hits: &[Hit],
    stored: &[StoredCandidate],
    found: &[Candidate],
    changes: &[CandidateChange],
) -> sqlx::Result<()> {
    let mut characters = Plan::default();
    let mut groups = Plan::default();
    for change in changes {
        let group = match *change {
            CandidateChange::Insert { found: f } | CandidateChange::Update { found: f, .. } => {
                found[f].group
            }
            CandidateChange::Delete { row } => stored[row].group,
        };
        let plan = if group { &mut groups } else { &mut characters };
        match *change {
            CandidateChange::Insert { found: f } => plan.inserts.push(&found[f], hits),
            CandidateChange::Update { found: f, .. } => plan.updates.push(&found[f], hits),
            CandidateChange::Delete { row } => plan.deletes.push(stored[row].subject.clone()),
        }
    }
    // An error drops the transaction, which rolls it back.
    let mut transaction = pool.begin().await?;
    refuse_if_overtaken(&mut transaction, product_id, stored).await?;
    save_characters(&mut transaction, product_id, &characters).await?;
    save_groups(&mut transaction, product_id, &groups).await?;
    sqlx::query!(
        "INSERT INTO candidate_runs (product_id, made_from, found)
         VALUES ($1::text::uuid, $2, $3)
         ON CONFLICT (product_id) DO UPDATE
         SET made_from = EXCLUDED.made_from, found = EXCLUDED.found, made_at = now()",
        product_id,
        made_from,
        i32::try_from(found.len()).unwrap_or(i32::MAX),
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await
}

/// The changes fit only the rows they were planned for. Without this, the rows another making
/// added or deleted meanwhile would stay wrong, and `made_from` would say that nothing is out of
/// date. People only add judged rows, judge rows and take a judgement back; the last is refused too.
async fn refuse_if_overtaken(
    transaction: &mut Transaction<'static, Postgres>,
    product_id: &str,
    stored: &[StoredCandidate],
) -> sqlx::Result<()> {
    // One save of a product at a time. Rows may still refer to the product meanwhile.
    sqlx::query_scalar!(
        r#"SELECT 1 AS "locked!" FROM products WHERE id = $1::text::uuid FOR NO KEY UPDATE"#,
        product_id,
    )
    .fetch_one(&mut **transaction)
    .await?;
    let now = read_stored(transaction, product_id).await?;
    let pairs = |rows: &[StoredCandidate], unjudged_only: bool| -> HashSet<(bool, String)> {
        rows.iter()
            .filter(|row| !(unjudged_only && row.judged))
            .map(|row| (row.group, row.subject.clone()))
            .collect()
    };
    let none_added = pairs(&now, true).is_subset(&pairs(stored, true));
    let none_deleted = pairs(stored, false).is_subset(&pairs(&now, false));
    if none_added && none_deleted {
        Ok(())
    } else {
        Err(sqlx::Error::Protocol(
            "the saved candidates changed since they were read".to_owned(),
        ))
    }
}

async fn save_characters(
    transaction: &mut Transaction<'static, Postgres>,
    product_id: &str,
    plan: &Plan,
) -> sqlx::Result<()> {
    sqlx::query!(
        "DELETE FROM product_characters
         WHERE product_id = $1::text::uuid AND character_id = ANY($2::text[]::uuid[])
           AND judgement IS NULL",
        product_id,
        &plan.deletes,
    )
    .execute(&mut **transaction)
    .await?;
    let rows = &plan.updates;
    sqlx::query!(
        "UPDATE product_characters p
         SET term = n.term, kind = n.kind, field = n.field, updated_at = now()
         FROM UNNEST($2::text[], $3::text[], $4::text[], $5::text[]) AS n (id, term, kind, field)
         WHERE p.product_id = $1::text::uuid AND p.character_id = n.id::uuid
           AND p.judgement IS NULL",
        product_id,
        &rows.subjects,
        &rows.terms,
        &rows.kinds,
        &rows.fields,
    )
    .execute(&mut **transaction)
    .await?;
    let rows = &plan.inserts;
    sqlx::query!(
        "INSERT INTO product_characters (product_id, character_id, term, kind, field)
         SELECT $1::text::uuid, n.id::uuid, n.term, n.kind, n.field
         FROM UNNEST($2::text[], $3::text[], $4::text[], $5::text[]) AS n (id, term, kind, field)
         ON CONFLICT (product_id, character_id) DO NOTHING",
        product_id,
        &rows.subjects,
        &rows.terms,
        &rows.kinds,
        &rows.fields,
    )
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn save_groups(
    transaction: &mut Transaction<'static, Postgres>,
    product_id: &str,
    plan: &Plan,
) -> sqlx::Result<()> {
    sqlx::query!(
        "DELETE FROM product_groups
         WHERE product_id = $1::text::uuid AND group_id = ANY($2::text[]::uuid[])
           AND judgement IS NULL",
        product_id,
        &plan.deletes,
    )
    .execute(&mut **transaction)
    .await?;
    let rows = &plan.updates;
    sqlx::query!(
        "UPDATE product_groups p
         SET term = n.term, kind = n.kind, field = n.field, updated_at = now()
         FROM UNNEST($2::text[], $3::text[], $4::text[], $5::text[]) AS n (id, term, kind, field)
         WHERE p.product_id = $1::text::uuid AND p.group_id = n.id::uuid
           AND p.judgement IS NULL",
        product_id,
        &rows.subjects,
        &rows.terms,
        &rows.kinds,
        &rows.fields,
    )
    .execute(&mut **transaction)
    .await?;
    let rows = &plan.inserts;
    sqlx::query!(
        "INSERT INTO product_groups (product_id, group_id, term, kind, field)
         SELECT $1::text::uuid, n.id::uuid, n.term, n.kind, n.field
         FROM UNNEST($2::text[], $3::text[], $4::text[], $5::text[]) AS n (id, term, kind, field)
         ON CONFLICT (product_id, group_id) DO NOTHING",
        product_id,
        &rows.subjects,
        &rows.terms,
        &rows.kinds,
        &rows.fields,
    )
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

/// The products whose candidates were never made, or were made from something else than now.
pub async fn outdated_products(pool: &PgPool, rules: i32) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar!(
        r#"SELECT p.id::text AS "id!"
           FROM products p LEFT JOIN candidate_runs r ON r.product_id = p.id
           WHERE r.made_from IS DISTINCT FROM candidate_source(p.id, $1)
           ORDER BY p.created_at, p.id"#,
        rules,
    )
    .fetch_all(pool)
    .await
}

/// How many products have had their candidates made, and how many of those have none.
pub async fn counts(pool: &PgPool) -> sqlx::Result<(i64, i64)> {
    let made = sqlx::query_scalar!(r#"SELECT count(*) AS "count!" FROM candidate_runs"#)
        .fetch_one(pool)
        .await?;
    let without =
        sqlx::query_scalar!(r#"SELECT count(*) AS "count!" FROM candidate_runs WHERE found = 0"#)
            .fetch_one(pool)
            .await?;
    Ok((made, without))
}
