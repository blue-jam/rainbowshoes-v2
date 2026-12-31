//! PostgreSQL queries and transactions for `/api/v1/admin` (plans/m3-review.md).

use std::collections::HashMap;

use sqlx::PgPool;

/// Row for `GET /api/v1/admin/products`.
pub struct ProductListRow {
    pub product_id: String,
    pub name: String,
    pub work_id: Option<String>,
    pub work_name: Option<String>,
    pub review_status: String,
    pub candidate_count: i64,
    pub unjudged_count: i64,
    pub completed_at: Option<String>,
    pub completed_by: Option<String>,
}

/// Row for `GET /api/v1/admin/products/{product_id}`.
pub struct ProductDetailRow {
    pub product_id: String,
    pub name: String,
    pub detail_text: Option<String>,
    pub work_id: Option<String>,
    pub work_name: Option<String>,
    pub review_status: String,
    pub completed_at: Option<String>,
    pub completed_by: Option<String>,
}

/// Candidate row (character or group) for `GET /api/v1/admin/products/{product_id}`.
pub struct ProductCandidateRow {
    pub subject: String,
    pub subject_type: String,
    pub name: String,
    pub term: String,
    pub kind: String,
    pub field: String,
    pub judgement: Option<String>,
    pub judged_at: Option<String>,
    pub added_manually: bool,
}

/// Character row for `GET /api/v1/admin/characters`.
pub struct CharacterRow {
    pub character_id: String,
    pub name: String,
}

/// Work association row for `GET /api/v1/admin/characters`.
pub struct CharacterWorkRow {
    pub character_id: String,
    pub work_id: String,
    pub work_name: String,
}

/// Alias row for `GET /api/v1/admin/characters`.
pub struct CharacterAliasRow {
    pub character_id: String,
    pub name: String,
}

/// Manual bucket row from `evaluation_buckets`.
pub struct ManualBucketRow {
    pub work_id: String,
    pub bucket: String,
}

/// Work total product count row.
pub struct WorkCountRow {
    pub work_id: String,
    pub product_count: i64,
}

/// Work summary row for `GET /api/v1/admin/evaluation/summary`.
pub struct SummaryWorkRow {
    pub work_id: String,
    pub work_name: String,
    pub product_count: i64,
    pub completed_count: i64,
}

/// Evaluation summary snapshot loaded in a single `REPEATABLE READ READ ONLY` transaction.
pub struct EvaluationSummarySnapshot {
    pub manual_buckets: Vec<ManualBucketRow>,
    pub work_counts: Vec<WorkCountRow>,
    pub works: Vec<SummaryWorkRow>,
    pub no_work_completed_count: i64,
}

/// Evaluation record product row loaded in `load_evaluation_records_snapshot`.
pub struct EvaluationProductRow {
    pub product_id: String,
    pub name: String,
    pub detail_text: Option<String>,
    pub work_id: Option<String>,
    pub work_name: Option<String>,
    pub review_status: String,
    pub completed_at: Option<String>,
    pub completed_by: Option<String>,
}

/// Character judgement row for a completed product.
pub struct CompletedCharacterJudgementRow {
    pub product_id: String,
    pub character_id: String,
    pub judgement: String,
    pub added_manually: bool,
}

/// Group judgement row for a completed product.
pub struct CompletedGroupJudgementRow {
    pub product_id: String,
    pub group_id: String,
    pub judgement: String,
}

/// Full evaluation snapshot loaded in a single `REPEATABLE READ READ ONLY` transaction.
pub struct RawEvaluationSnapshot {
    pub products: Vec<EvaluationProductRow>,
    pub manual_buckets: Vec<ManualBucketRow>,
    pub work_counts: Vec<WorkCountRow>,
    pub character_judgements: Vec<CompletedCharacterJudgementRow>,
    pub group_judgements: Vec<CompletedGroupJudgementRow>,
}

/// Result of approving or rejecting a candidate.
pub enum JudgeOutcome {
    Updated,
    ProductNotFound,
    CandidateNotFound,
    ConflictCompleted,
    ConflictManualReject,
    ConflictAmbiguousSubject,
}

/// Result of manually adding a character to a product.
pub enum AddManualCharacterOutcome {
    Created(ProductCandidateRow),
    ProductNotFound,
    CharacterNotFound,
    ConflictCompleted,
    ConflictDuplicate,
}

/// Result of deleting a manually added character from a product.
pub enum DeleteManualCharacterOutcome {
    Deleted,
    ProductNotFound,
    CandidateNotFound,
    ConflictCompleted,
    ConflictNotManual,
}

/// Result of completing a product review.
pub enum CompleteReviewOutcome {
    Completed,
    ProductNotFound,
    ConflictUnjudged,
}

/// Result of setting or deleting a work evaluation bucket override.
pub enum BucketMutationOutcome {
    Ok,
    WorkNotFound,
}

struct ExistingCandidateRow {
    judgement: Option<String>,
    added_manually: bool,
}

struct ExistingGroupRow {
    judgement: Option<String>,
}

pub async fn list_products(
    pool: &PgPool,
    status: Option<&str>,
    cursor: Option<&str>,
    limit: i64,
) -> sqlx::Result<Vec<ProductListRow>> {
    let fetch_limit = limit + 1;
    sqlx::query_as!(
        ProductListRow,
        r#"SELECT p.id::text AS "product_id!",
                  p.name AS "name!",
                  p.work_id::text AS work_id,
                  w.name AS "work_name?",
                  COALESCE(pr.status, 'pending') AS "review_status!",
                  (
                      (SELECT count(*) FROM product_characters pc WHERE pc.product_id = p.id)
                      + (SELECT count(*) FROM product_groups pg WHERE pg.product_id = p.id)
                  ) AS "candidate_count!",
                  (
                      (SELECT count(*) FROM product_characters pc WHERE pc.product_id = p.id AND pc.judgement IS NULL)
                      + (SELECT count(*) FROM product_groups pg WHERE pg.product_id = p.id AND pg.judgement IS NULL)
                  ) AS "unjudged_count!",
                  to_char(pr.completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS completed_at,
                  pr.completed_by AS "completed_by?"
           FROM products p
           LEFT JOIN works w ON w.id = p.work_id
           LEFT JOIN product_reviews pr ON pr.product_id = p.id
           WHERE ($1::text IS NULL OR COALESCE(pr.status, 'pending') = $1)
             AND ($2::text IS NULL OR p.id > $2::text::uuid)
           ORDER BY p.id ASC
           LIMIT $3"#,
        status,
        cursor,
        fetch_limit,
    )
    .fetch_all(pool)
    .await
}

pub async fn get_product_detail(
    pool: &PgPool,
    product_id: &str,
) -> sqlx::Result<Option<(ProductDetailRow, Vec<ProductCandidateRow>)>> {
    let mut tx = pool
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await?;
    let product = sqlx::query_as!(
        ProductDetailRow,
        r#"SELECT p.id::text AS "product_id!",
                  p.name AS "name!",
                  (SELECT o.detail_text FROM offers o
                   WHERE o.product_id = p.id AND o.detail_text IS NOT NULL
                   ORDER BY o.created_at, o.id LIMIT 1) AS detail_text,
                  p.work_id::text AS work_id,
                  w.name AS "work_name?",
                  COALESCE(pr.status, 'pending') AS "review_status!",
                  to_char(pr.completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS completed_at,
                  pr.completed_by AS "completed_by?"
           FROM products p
           LEFT JOIN works w ON w.id = p.work_id
           LEFT JOIN product_reviews pr ON pr.product_id = p.id
           WHERE p.id = $1::text::uuid"#,
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(product) = product else {
        tx.commit().await?;
        return Ok(None);
    };

    let candidates = sqlx::query_as!(
        ProductCandidateRow,
        r#"SELECT subject AS "subject!",
                  subject_type AS "subject_type!",
                  name AS "name!",
                  term AS "term!",
                  kind AS "kind!",
                  field AS "field!",
                  judgement,
                  judged_at,
                  added_manually AS "added_manually!"
           FROM (
               SELECT pc.character_id::text AS subject,
                      'character'::text AS subject_type,
                      c.name AS name,
                      pc.term AS term,
                      pc.kind AS kind,
                      pc.field AS field,
                      pc.judgement AS judgement,
                      to_char(pc.judged_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS judged_at,
                      pc.added_manually AS added_manually
               FROM product_characters pc
               JOIN characters c ON c.id = pc.character_id
               WHERE pc.product_id = $1::text::uuid
               UNION ALL
               SELECT pg.group_id::text AS subject,
                      'group'::text AS subject_type,
                      g.name AS name,
                      pg.term AS term,
                      pg.kind AS kind,
                      pg.field AS field,
                      pg.judgement AS judgement,
                      to_char(pg.judged_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS judged_at,
                      false AS added_manually
               FROM product_groups pg
               JOIN character_groups g ON g.id = pg.group_id
               WHERE pg.product_id = $1::text::uuid
           ) combined
           ORDER BY subject_type ASC, subject ASC"#,
        product_id,
    )
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Some((product, candidates)))
}

pub async fn search_characters(
    pool: &PgPool,
    like_pattern: Option<&str>,
    work_id: Option<&str>,
    cursor: Option<&str>,
    limit: i64,
) -> sqlx::Result<(
    Vec<CharacterRow>,
    HashMap<String, Vec<(String, String)>>,
    HashMap<String, Vec<String>>,
)> {
    let fetch_limit = limit + 1;
    let mut tx = pool
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await?;

    let rows = sqlx::query_as!(
        CharacterRow,
        r#"SELECT c.id::text AS "character_id!",
                  c.name AS "name!"
           FROM characters c
           WHERE ($1::text IS NULL OR (
                     c.name ILIKE $1 ESCAPE '\'
                     OR c.normalized_name ILIKE $1 ESCAPE '\'
                     OR EXISTS (
                         SELECT 1 FROM character_aliases ca
                         WHERE ca.character_id = c.id
                           AND ca.name ILIKE $1 ESCAPE '\'
                     )
                 ))
             AND ($2::text IS NULL OR (
                     c.work_id = $2::text::uuid
                     OR EXISTS (
                         SELECT 1 FROM character_works cw
                         WHERE cw.character_id = c.id
                           AND cw.work_id = $2::text::uuid
                     )
                 ))
             AND ($3::text IS NULL OR c.id > $3::text::uuid)
           ORDER BY c.id ASC
           LIMIT $4"#,
        like_pattern,
        work_id,
        cursor,
        fetch_limit,
    )
    .fetch_all(&mut *tx)
    .await?;

    let page_len = rows.len().min(limit as usize);
    let ids: Vec<String> = rows
        .iter()
        .take(page_len)
        .map(|r| r.character_id.clone())
        .collect();

    let mut works_by_char: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut aliases_by_char: HashMap<String, Vec<String>> = HashMap::new();

    if !ids.is_empty() {
        let work_rows = sqlx::query_as!(
            CharacterWorkRow,
            r#"SELECT cw_union.character_id::text AS "character_id!",
                      w.id::text AS "work_id!",
                      w.name AS "work_name!"
               FROM (
                   SELECT c.id AS character_id, c.work_id AS work_id
                   FROM characters c
                   WHERE c.id = ANY($1::text[]::uuid[])
                   UNION
                   SELECT cw.character_id, cw.work_id
                   FROM character_works cw
                   WHERE cw.character_id = ANY($1::text[]::uuid[])
               ) cw_union
               JOIN works w ON w.id = cw_union.work_id
               ORDER BY cw_union.character_id ASC, w.id ASC"#,
            &ids,
        )
        .fetch_all(&mut *tx)
        .await?;

        for row in work_rows {
            works_by_char
                .entry(row.character_id)
                .or_default()
                .push((row.work_id, row.work_name));
        }

        let alias_rows = sqlx::query_as!(
            CharacterAliasRow,
            r#"SELECT character_id::text AS "character_id!",
                      name AS "name!"
               FROM character_aliases
               WHERE character_id = ANY($1::text[]::uuid[])
               ORDER BY character_id ASC, name ASC"#,
            &ids,
        )
        .fetch_all(&mut *tx)
        .await?;

        for row in alias_rows {
            aliases_by_char
                .entry(row.character_id)
                .or_default()
                .push(row.name);
        }
    }

    tx.commit().await?;
    Ok((rows, works_by_char, aliases_by_char))
}

pub async fn judge_candidate(
    pool: &PgPool,
    product_id: &str,
    subject: &str,
    target_judgement: &str,
) -> sqlx::Result<JudgeOutcome> {
    let mut tx = pool.begin().await?;

    let exists = sqlx::query_scalar!(
        r#"SELECT id::text AS "id!" FROM products WHERE id = $1::text::uuid FOR UPDATE"#,
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if exists.is_none() {
        return Ok(JudgeOutcome::ProductNotFound);
    }

    let review_status = sqlx::query_scalar!(
        "SELECT status FROM product_reviews WHERE product_id = $1::text::uuid",
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    let is_completed = review_status.as_deref() == Some("completed");

    let char_row = sqlx::query_as!(
        ExistingCandidateRow,
        r#"SELECT judgement, added_manually AS "added_manually!"
           FROM product_characters
           WHERE product_id = $1::text::uuid AND character_id = $2::text::uuid"#,
        product_id,
        subject,
    )
    .fetch_optional(&mut *tx)
    .await?;

    let group_row = sqlx::query_as!(
        ExistingGroupRow,
        r#"SELECT judgement
           FROM product_groups
           WHERE product_id = $1::text::uuid AND group_id = $2::text::uuid"#,
        product_id,
        subject,
    )
    .fetch_optional(&mut *tx)
    .await?;

    match (char_row, group_row) {
        (Some(_), Some(_)) => Ok(JudgeOutcome::ConflictAmbiguousSubject),
        (None, None) => Ok(JudgeOutcome::CandidateNotFound),
        (Some(row), None) => {
            if is_completed {
                return Ok(JudgeOutcome::ConflictCompleted);
            }
            if row.added_manually && target_judgement == "rejected" {
                return Ok(JudgeOutcome::ConflictManualReject);
            }
            if row.judgement.as_deref() != Some(target_judgement) {
                sqlx::query!(
                    "UPDATE product_characters
                     SET judgement = $3, judged_at = now(), updated_at = now()
                     WHERE product_id = $1::text::uuid AND character_id = $2::text::uuid",
                    product_id,
                    subject,
                    target_judgement,
                )
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            Ok(JudgeOutcome::Updated)
        }
        (None, Some(row)) => {
            if is_completed {
                return Ok(JudgeOutcome::ConflictCompleted);
            }
            if row.judgement.as_deref() != Some(target_judgement) {
                sqlx::query!(
                    "UPDATE product_groups
                     SET judgement = $3, judged_at = now(), updated_at = now()
                     WHERE product_id = $1::text::uuid AND group_id = $2::text::uuid",
                    product_id,
                    subject,
                    target_judgement,
                )
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            Ok(JudgeOutcome::Updated)
        }
    }
}

pub async fn add_manual_character(
    pool: &PgPool,
    product_id: &str,
    character_id: &str,
) -> sqlx::Result<AddManualCharacterOutcome> {
    let mut tx = pool.begin().await?;

    let product_exists = sqlx::query_scalar!(
        r#"SELECT id::text AS "id!" FROM products WHERE id = $1::text::uuid FOR UPDATE"#,
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if product_exists.is_none() {
        return Ok(AddManualCharacterOutcome::ProductNotFound);
    }

    let character_name = sqlx::query_scalar!(
        r#"SELECT name AS "name!" FROM characters WHERE id = $1::text::uuid"#,
        character_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(character_name) = character_name else {
        return Ok(AddManualCharacterOutcome::CharacterNotFound);
    };

    let review_status = sqlx::query_scalar!(
        "SELECT status FROM product_reviews WHERE product_id = $1::text::uuid",
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if review_status.as_deref() == Some("completed") {
        return Ok(AddManualCharacterOutcome::ConflictCompleted);
    }

    let existing = sqlx::query_scalar!(
        r#"SELECT 1 AS "one!" FROM product_characters
           WHERE product_id = $1::text::uuid AND character_id = $2::text::uuid"#,
        product_id,
        character_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if existing.is_some() {
        return Ok(AddManualCharacterOutcome::ConflictDuplicate);
    }

    let judged_at = sqlx::query_scalar!(
        r#"INSERT INTO product_characters (
               product_id, character_id, term, kind, field, judgement, judged_at, added_manually
           )
           VALUES (
               $1::text::uuid, $2::text::uuid, $3, 'full_name', 'detail', 'approved', now(), true
           )
           RETURNING to_char(judged_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "judged_at!""#,
        product_id,
        character_id,
        character_name,
    )
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(AddManualCharacterOutcome::Created(ProductCandidateRow {
        subject: character_id.to_owned(),
        subject_type: "character".to_owned(),
        name: character_name.clone(),
        term: character_name,
        kind: "full_name".to_owned(),
        field: "detail".to_owned(),
        judgement: Some("approved".to_owned()),
        judged_at: Some(judged_at),
        added_manually: true,
    }))
}

pub async fn delete_manual_character(
    pool: &PgPool,
    product_id: &str,
    character_id: &str,
) -> sqlx::Result<DeleteManualCharacterOutcome> {
    let mut tx = pool.begin().await?;

    let product_exists = sqlx::query_scalar!(
        r#"SELECT id::text AS "id!" FROM products WHERE id = $1::text::uuid FOR UPDATE"#,
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if product_exists.is_none() {
        return Ok(DeleteManualCharacterOutcome::ProductNotFound);
    }

    let row = sqlx::query_as!(
        ExistingCandidateRow,
        r#"SELECT judgement, added_manually AS "added_manually!"
           FROM product_characters
           WHERE product_id = $1::text::uuid AND character_id = $2::text::uuid"#,
        product_id,
        character_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(DeleteManualCharacterOutcome::CandidateNotFound);
    };

    let review_status = sqlx::query_scalar!(
        "SELECT status FROM product_reviews WHERE product_id = $1::text::uuid",
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if review_status.as_deref() == Some("completed") {
        return Ok(DeleteManualCharacterOutcome::ConflictCompleted);
    }
    if !row.added_manually {
        return Ok(DeleteManualCharacterOutcome::ConflictNotManual);
    }

    sqlx::query!(
        "DELETE FROM product_characters
         WHERE product_id = $1::text::uuid AND character_id = $2::text::uuid
           AND added_manually = true",
        product_id,
        character_id,
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(DeleteManualCharacterOutcome::Deleted)
}

pub async fn complete_review(
    pool: &PgPool,
    product_id: &str,
    completed_by: &str,
) -> sqlx::Result<CompleteReviewOutcome> {
    let mut tx = pool.begin().await?;

    let product_exists = sqlx::query_scalar!(
        r#"SELECT id::text AS "id!" FROM products WHERE id = $1::text::uuid FOR UPDATE"#,
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if product_exists.is_none() {
        return Ok(CompleteReviewOutcome::ProductNotFound);
    }

    let review_status = sqlx::query_scalar!(
        "SELECT status FROM product_reviews WHERE product_id = $1::text::uuid",
        product_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if review_status.as_deref() == Some("completed") {
        tx.commit().await?;
        return Ok(CompleteReviewOutcome::Completed);
    }

    let unjudged_count = sqlx::query_scalar!(
        r#"SELECT (
               (SELECT count(*) FROM product_characters WHERE product_id = $1::text::uuid AND judgement IS NULL)
               + (SELECT count(*) FROM product_groups WHERE product_id = $1::text::uuid AND judgement IS NULL)
           ) AS "unjudged!""#,
        product_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    if unjudged_count > 0 {
        return Ok(CompleteReviewOutcome::ConflictUnjudged);
    }

    sqlx::query!(
        "INSERT INTO product_reviews (product_id, status, completed_at, completed_by, updated_at)
         VALUES ($1::text::uuid, 'completed', now(), $2, now())
         ON CONFLICT (product_id) DO UPDATE
         SET status = 'completed',
             completed_at = now(),
             completed_by = EXCLUDED.completed_by,
             updated_at = now()",
        product_id,
        completed_by,
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(CompleteReviewOutcome::Completed)
}

pub async fn load_evaluation_summary_snapshot(
    pool: &PgPool,
) -> sqlx::Result<EvaluationSummarySnapshot> {
    let mut tx = pool
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await?;

    let manual_buckets = sqlx::query_as!(
        ManualBucketRow,
        r#"SELECT work_id::text AS "work_id!", bucket AS "bucket!"
           FROM evaluation_buckets
           ORDER BY work_id ASC"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let work_counts = sqlx::query_as!(
        WorkCountRow,
        r#"SELECT work_id::text AS "work_id!", count(*) AS "product_count!"
           FROM products
           WHERE work_id IS NOT NULL
           GROUP BY work_id
           ORDER BY work_id ASC"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let works = sqlx::query_as!(
        SummaryWorkRow,
        r#"SELECT w.id::text AS "work_id!",
                  w.name AS "work_name!",
                  COALESCE(p_agg.product_count, 0) AS "product_count!",
                  COALESCE(p_agg.completed_count, 0) AS "completed_count!"
           FROM works w
           LEFT JOIN (
               SELECT p.work_id,
                      count(*) AS product_count,
                      count(*) FILTER (WHERE pr.status = 'completed') AS completed_count
               FROM products p
               LEFT JOIN product_reviews pr ON pr.product_id = p.id
               WHERE p.work_id IS NOT NULL
               GROUP BY p.work_id
           ) p_agg ON p_agg.work_id = w.id
           WHERE COALESCE(p_agg.product_count, 0) > 0
              OR EXISTS (SELECT 1 FROM evaluation_buckets eb WHERE eb.work_id = w.id)
           ORDER BY COALESCE(p_agg.completed_count, 0) DESC,
                    COALESCE(p_agg.product_count, 0) DESC,
                    w.id ASC"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let no_work_completed_count = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!"
           FROM products p
           JOIN product_reviews pr ON pr.product_id = p.id
           WHERE p.work_id IS NULL AND pr.status = 'completed'"#,
    )
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(EvaluationSummarySnapshot {
        manual_buckets,
        work_counts,
        works,
        no_work_completed_count,
    })
}

pub async fn load_raw_evaluation_snapshot(pool: &PgPool) -> sqlx::Result<RawEvaluationSnapshot> {
    let mut tx = pool
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await?;

    let products = sqlx::query_as!(
        EvaluationProductRow,
        r#"SELECT p.id::text AS "product_id!",
                  p.name AS "name!",
                  (SELECT o.detail_text FROM offers o
                   WHERE o.product_id = p.id AND o.detail_text IS NOT NULL
                   ORDER BY o.created_at, o.id LIMIT 1) AS detail_text,
                  p.work_id::text AS work_id,
                  w.name AS "work_name?",
                  COALESCE(pr.status, 'pending') AS "review_status!",
                  to_char(pr.completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS completed_at,
                  pr.completed_by AS "completed_by?"
           FROM products p
           LEFT JOIN works w ON w.id = p.work_id
           LEFT JOIN product_reviews pr ON pr.product_id = p.id
           ORDER BY p.id ASC"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let manual_buckets = sqlx::query_as!(
        ManualBucketRow,
        r#"SELECT work_id::text AS "work_id!", bucket AS "bucket!"
           FROM evaluation_buckets
           ORDER BY work_id ASC"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let work_counts = sqlx::query_as!(
        WorkCountRow,
        r#"SELECT work_id::text AS "work_id!", count(*) AS "product_count!"
           FROM products
           WHERE work_id IS NOT NULL
           GROUP BY work_id
           ORDER BY work_id ASC"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let character_judgements = sqlx::query_as!(
        CompletedCharacterJudgementRow,
        r#"SELECT pc.product_id::text AS "product_id!",
                  pc.character_id::text AS "character_id!",
                  pc.judgement AS "judgement!",
                  pc.added_manually AS "added_manually!"
           FROM product_characters pc
           JOIN product_reviews pr ON pr.product_id = pc.product_id
           WHERE pr.status = 'completed'
             AND pc.judgement IS NOT NULL
           ORDER BY pc.product_id ASC, pc.character_id ASC"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let group_judgements = sqlx::query_as!(
        CompletedGroupJudgementRow,
        r#"SELECT pg.product_id::text AS "product_id!",
                  pg.group_id::text AS "group_id!",
                  pg.judgement AS "judgement!"
           FROM product_groups pg
           JOIN product_reviews pr ON pr.product_id = pg.product_id
           WHERE pr.status = 'completed'
             AND pg.judgement IS NOT NULL
           ORDER BY pg.product_id ASC, pg.group_id ASC"#,
    )
    .fetch_all(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(RawEvaluationSnapshot {
        products,
        manual_buckets,
        work_counts,
        character_judgements,
        group_judgements,
    })
}

pub async fn set_evaluation_bucket(
    pool: &PgPool,
    work_id: &str,
    bucket: &str,
    updated_by: &str,
) -> sqlx::Result<BucketMutationOutcome> {
    let mut tx = pool.begin().await?;
    let work_exists = sqlx::query_scalar!(
        r#"SELECT id::text AS "id!" FROM works WHERE id = $1::text::uuid"#,
        work_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if work_exists.is_none() {
        return Ok(BucketMutationOutcome::WorkNotFound);
    }

    sqlx::query!(
        "INSERT INTO evaluation_buckets (work_id, bucket, updated_by, updated_at)
         VALUES ($1::text::uuid, $2, $3, now())
         ON CONFLICT (work_id) DO UPDATE
         SET bucket = EXCLUDED.bucket,
             updated_by = EXCLUDED.updated_by,
             updated_at = now()",
        work_id,
        bucket,
        updated_by,
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(BucketMutationOutcome::Ok)
}

pub async fn delete_evaluation_bucket(
    pool: &PgPool,
    work_id: &str,
) -> sqlx::Result<BucketMutationOutcome> {
    let mut tx = pool.begin().await?;
    let work_exists = sqlx::query_scalar!(
        r#"SELECT id::text AS "id!" FROM works WHERE id = $1::text::uuid"#,
        work_id,
    )
    .fetch_optional(&mut *tx)
    .await?;
    if work_exists.is_none() {
        return Ok(BucketMutationOutcome::WorkNotFound);
    }

    sqlx::query!(
        "DELETE FROM evaluation_buckets WHERE work_id = $1::text::uuid",
        work_id,
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(BucketMutationOutcome::Ok)
}
