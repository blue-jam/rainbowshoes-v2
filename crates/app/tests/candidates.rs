//! Making candidates against a real PostgreSQL and the real Sudachi dictionary
//! (`docker compose up -d postgres`, DATABASE_URL and SUDACHI_DICTIONARY). Every product is
//! invented.

// The trust gate verifies every test target of a crate that has `pdd_spot` tests.
#[allow(unused_imports)]
use vstd::prelude::*;

use std::path::PathBuf;

use rainbowshoes_app::candidates::{
    GenerateOutcome, Generator, Material, Round, generate_candidates, generate_outdated,
    load_material, save_candidates,
};
use rainbowshoes_app::db::Db;
use rainbowshoes_domain::candidate::{plan_candidate_changes, select_candidates};
use sqlx::PgPool;

fn generator(pool: &PgPool) -> Generator {
    let dictionary = std::env::var_os("SUDACHI_DICTIONARY")
        .expect("SUDACHI_DICTIONARY names Sudachi's system_core.dic (README.md)");
    Generator::new(Db::from_pool(pool.clone()), &PathBuf::from(dictionary)).unwrap()
}

async fn set(pool: &PgPool, query: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(query.to_owned()))
        .execute(pool)
        .await
        .unwrap();
}

async fn id(pool: &PgPool, query: &str) -> String {
    sqlx::query_scalar(sqlx::AssertSqlSafe(query.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn work(pool: &PgPool, name: &str) -> String {
    let query = format!(
        "INSERT INTO works (wikidata_id, name, source_url)
         VALUES ('Q' || gen_random_uuid(), '{name}', 'https://example.invalid/') RETURNING id::text"
    );
    id(pool, &query).await
}

/// A character with its primary work.
async fn character(pool: &PgPool, work: &str, name: &str) -> String {
    let query = format!(
        "INSERT INTO characters (work_id, normalized_name, name, source_url)
         VALUES ('{work}', replace('{name}', ' ', ''), '{name}', 'https://example.invalid/')
         RETURNING id::text"
    );
    id(pool, &query).await
}

/// A group of the work and its members.
async fn group(pool: &PgPool, work: &str, name: &str, members: &[&str]) -> String {
    let query = format!(
        "INSERT INTO character_groups (work_id, normalized_name, name, source_url)
         VALUES ('{work}', '{name}', '{name}', 'https://example.invalid/') RETURNING id::text"
    );
    let group = id(pool, &query).await;
    for member in members {
        let query = format!("INSERT INTO group_members VALUES ('{group}', '{member}')");
        set(pool, &query).await;
    }
    group
}

/// A product with its page's text. An empty work or text is none.
async fn product(pool: &PgPool, work: &str, name: &str, text: &str) -> String {
    let query = format!(
        "WITH product AS (
             INSERT INTO products (name, work_id) VALUES ('{name}', NULLIF('{work}', '')::uuid)
             RETURNING id
         ), offer AS (
             INSERT INTO offers (product_id, site, site_product_id, url, status, detail_text)
             SELECT id, 'amnibus', id::text, id::text, 'on_sale', NULLIF('{text}', '')
             FROM product
         )
         SELECT id::text FROM product"
    );
    id(pool, &query).await
}

/// (name, term, kind, field) of each character and group, by name.
async fn saved(pool: &PgPool, product: &str) -> Vec<(String, String, String, String)> {
    sqlx::query_as(
        "SELECT c.name, p.term, p.kind, p.field
         FROM product_characters p JOIN characters c ON c.id = p.character_id
         WHERE p.product_id = $1::text::uuid
         UNION ALL
         SELECT g.name, p.term, p.kind, p.field
         FROM product_groups p JOIN character_groups g ON g.id = p.group_id
         WHERE p.product_id = $1::text::uuid
         ORDER BY 1",
    )
    .bind(product)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn names(pool: &PgPool, product: &str) -> Vec<String> {
    let rows = saved(pool, product).await;
    rows.into_iter().map(|(name, ..)| name).collect()
}

fn row(name: &str, term: &str, kind: &str, field: &str) -> (String, String, String, String) {
    (name.into(), term.into(), kind.into(), field.into())
}

/// (term, judgement, a time of judging is there)
async fn judgement(pool: &PgPool, product: &str) -> (String, Option<String>, bool) {
    sqlx::query_as(
        "SELECT term, judgement, judged_at IS NOT NULL FROM product_characters
         WHERE product_id = $1::text::uuid",
    )
    .bind(product)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// What the latest making recorded: how many were found.
async fn recorded(pool: &PgPool, product: &str) -> Option<i32> {
    sqlx::query_scalar("SELECT found FROM candidate_runs WHERE product_id = $1::text::uuid")
        .bind(product)
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn make(pool: &PgPool, product: &str) {
    let outcome = generate_candidates(&mut generator(pool), product).await;
    assert!(matches!(outcome, GenerateOutcome::Committed));
}

/// The rest of the job, for what was read before.
async fn finish(generator: &mut Generator, product: &str, material: &Material) -> bool {
    let found = select_candidates(
        &material.hits,
        &material.work_names,
        &material.members,
        material.has_work,
    );
    let changes = plan_candidate_changes(&material.stored, &found);
    save_candidates(generator, product, material, &found, &changes).await
}

const JUDGE: &str = "UPDATE product_characters SET judgement = 'rejected', judged_at = now()";

#[sqlx::test(migrations = "../../migrations")]
async fn names_outside_the_scope_are_not_looked_for(pool: PgPool) {
    let (a, b) = (work(&pool, "作品甲").await, work(&pool, "作品乙").await);
    character(&pool, &a, "星野灯子").await;
    character(&pool, &b, "月島澪奈").await;
    let product = product(&pool, &a, "缶バッジ", "星野灯子と月島澪奈の絵柄").await;
    make(&pool, &product).await;
    let expected = [row("星野灯子", "星野灯子", "full_name", "detail")];
    assert_eq!(saved(&pool, &product).await, expected);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_latin_name_next_to_kana_is_found(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    let miku = character(&pool, &work, "初音ミク").await;
    set(
        &pool,
        &format!("INSERT INTO character_aliases VALUES ('{miku}', 'Miku')"),
    )
    .await;
    let near = product(&pool, &work, "缶バッジ", "初音mikuの缶バッジ").await;
    let inside = product(&pool, &work, "缶バッジ", "mikumiku2の缶バッジ").await;
    make(&pool, &near).await;
    make(&pool, &inside).await;
    let expected = [row("初音ミク", "Miku", "alias", "detail")];
    assert_eq!(saved(&pool, &near).await, expected);
    assert!(saved(&pool, &inside).await.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn white_space_and_width_make_no_difference(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    character(&pool, &work, "後藤ひとり").await;
    character(&pool, &work, "ＡＢＣ太郎").await;
    let product = product(&pool, &work, "缶バッジ", "後藤　ひとり、abc 太郎").await;
    make(&pool, &product).await;
    let mut found = names(&pool, &product).await;
    found.sort_unstable();
    assert_eq!(found, ["後藤ひとり", "ＡＢＣ太郎"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn related_works_and_the_members_of_groups_are_read(pool: PgPool) {
    let (a, b, c) = (
        work(&pool, "作品甲").await,
        work(&pool, "作品乙").await,
        work(&pool, "作品丙").await,
    );
    // The relation is kept in the order of the IDs, so it is followed both ways.
    for (one, other) in [(&a, &b), (&b, &c)] {
        let query = format!(
            "INSERT INTO work_relations
             VALUES (LEAST('{one}'::uuid, '{other}'), GREATEST('{one}'::uuid, '{other}'))"
        );
        set(&pool, &query).await;
    }
    character(&pool, &b, "星野灯子").await;
    // Two relations away.
    character(&pool, &c, "月島澪奈").await;
    // Its primary work is another, but it is in this one too.
    let guest = character(&pool, &c, "来栖真帆").await;
    let query = format!("INSERT INTO character_works VALUES ('{guest}', '{a}')");
    set(&pool, &query).await;
    let member = character(&pool, &a, "朝倉ゆい").await;
    group(&pool, &a, "流星楽団", &[&member]).await;
    let text = "星野灯子、月島澪奈、来栖真帆、流星楽団";
    let from_a = product(&pool, &a, "缶バッジ", text).await;
    let from_b = product(&pool, &b, "缶バッジ", text).await;
    make(&pool, &from_a).await;
    make(&pool, &from_b).await;
    let expected = [
        row("星野灯子", "星野灯子", "full_name", "detail"),
        row("朝倉ゆい", "流星楽団", "group", "detail"),
        row("来栖真帆", "来栖真帆", "full_name", "detail"),
        row("流星楽団", "流星楽団", "group", "detail"),
    ];
    let mut found = saved(&pool, &from_a).await;
    found.sort();
    let mut wanted = expected.to_vec();
    wanted.sort();
    assert_eq!(found, wanted);
    // From the middle one, both of the others are one relation away.
    assert_eq!(names(&pool, &from_b).await.len(), 5);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_row_judged_after_the_load_stays_as_it_was(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    character(&pool, &work, "星野灯子").await;
    let product = product(&pool, &work, "星野灯子 缶バッジ", "").await;
    make(&pool, &product).await;
    set(&pool, "UPDATE product_characters SET term = '前の語'").await;
    let mut generator = generator(&pool);
    // An update, then a deletion, of a row judged in between.
    for name in ["星野灯子 缶バッジ", "缶バッジ"] {
        set(&pool, &format!("UPDATE products SET name = '{name}'")).await;
        set(
            &pool,
            "UPDATE product_characters SET judgement = NULL, judged_at = NULL",
        )
        .await;
        let material = load_material(&mut generator, &product).await.unwrap();
        set(&pool, JUDGE).await;
        assert!(finish(&mut generator, &product, &material).await);
        let kept = ("前の語".to_owned(), Some("rejected".to_owned()), true);
        assert_eq!(judgement(&pool, &product).await, kept);
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_judgement_is_never_written(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    let hoshino = character(&pool, &work, "星野灯子").await;
    let alias = format!("INSERT INTO character_aliases VALUES ('{hoshino}', 'とこちゃん')");
    set(&pool, &alias).await;
    let product = product(&pool, &work, "とこちゃん 缶バッジ", "").await;
    make(&pool, &product).await;
    let expected = ("とこちゃん".to_owned(), None, false);
    assert_eq!(judgement(&pool, &product).await, expected);
    set(&pool, "UPDATE products SET name = '星野灯子 缶バッジ'").await;
    make(&pool, &product).await;
    let expected = ("星野灯子".to_owned(), None, false);
    assert_eq!(judgement(&pool, &product).await, expected);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_pair_added_after_the_load_stays_one_row(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    let hoshino = character(&pool, &work, "星野灯子").await;
    let product = product(&pool, &work, "星野灯子 缶バッジ", "").await;
    let mut generator = generator(&pool);
    let material = load_material(&mut generator, &product).await.unwrap();
    let query = format!(
        "INSERT INTO product_characters
             (product_id, character_id, term, kind, field, judgement, judged_at)
         VALUES ('{product}', '{hoshino}', '人の書いた語', 'alias', 'detail', 'approved', now())"
    );
    set(&pool, &query).await;
    assert!(finish(&mut generator, &product, &material).await);
    let kept = ("人の書いた語".to_owned(), Some("approved".to_owned()), true);
    assert_eq!(judgement(&pool, &product).await, kept);
    assert_eq!(names(&pool, &product).await.len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_failed_save_is_no_success_and_changes_nothing(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    character(&pool, &work, "星野灯子").await;
    character(&pool, &work, "月島澪奈").await;
    let product = product(&pool, &work, "星野灯子 缶バッジ", "").await;
    make(&pool, &product).await;
    let before = saved(&pool, &product).await;
    // The rows of candidates are written first, so this fails half-way.
    set(
        &pool,
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql
             AS $$ BEGIN RAISE EXCEPTION 'refused'; END $$;
         CREATE TRIGGER refuse BEFORE INSERT OR UPDATE ON candidate_runs
             FOR EACH ROW EXECUTE FUNCTION refuse();
         UPDATE products SET name = '月島澪奈 缶バッジ'",
    )
    .await;
    let mut generator = generator(&pool);
    let outcome = generate_candidates(&mut generator, &product).await;
    assert!(matches!(outcome, GenerateOutcome::SaveFailed));
    assert_eq!(saved(&pool, &product).await, before);
    // It is still out of date, so the next round tries it again.
    let round = generate_outdated(&mut generator).await.unwrap();
    assert_eq!((round.committed, round.failed), (0, 1));
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_product_that_cannot_be_read_is_a_failed_load(pool: PgPool) {
    let mut generator = generator(&pool);
    for product in ["00000000-0000-0000-0000-000000000000", "not an ID"] {
        let outcome = generate_candidates(&mut generator, product).await;
        assert!(matches!(outcome, GenerateOutcome::LoadFailed));
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn finding_nothing_is_saved_and_recorded(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    character(&pool, &work, "星野灯子").await;
    let product = product(&pool, &work, "缶バッジ", "全5種").await;
    assert_eq!(recorded(&pool, &product).await, None);
    make(&pool, &product).await;
    assert_eq!(recorded(&pool, &product).await, Some(0));
    assert!(saved(&pool, &product).await.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn only_products_that_changed_are_made_again(pool: PgPool) {
    let a = work(&pool, "作品甲").await;
    let one = product(&pool, &a, "缶バッジ", "文章").await;
    product(&pool, &a, "アクスタ", "文章").await;
    product(&pool, "", "色紙", "").await;
    let mut generator = generator(&pool);
    let committed = |committed| Round {
        committed,
        failed: 0,
    };
    let mut round = async || generate_outdated(&mut generator).await.unwrap();
    assert_eq!(round().await, committed(3));
    assert_eq!(round().await, committed(0));
    // Each thing the candidates are made from, for one product.
    for change in [
        format!("UPDATE products SET name = '新しい名前' WHERE id = '{one}'"),
        format!("UPDATE offers SET detail_text = '新しい文章' WHERE product_id = '{one}'"),
        format!("UPDATE products SET work_id = NULL WHERE id = '{one}'"),
    ] {
        set(&pool, &change).await;
        assert_eq!(round().await, committed(1), "{change}");
        assert_eq!(round().await, committed(0), "{change}");
    }
    // A failed import changes nothing. A committed one may have changed every name.
    set(&pool, "INSERT INTO master_imports DEFAULT VALUES").await;
    assert_eq!(round().await, committed(0));
    set(
        &pool,
        "INSERT INTO master_imports (finished_at, committed) VALUES (now(), true)",
    )
    .await;
    assert_eq!(round().await, committed(3));
    // An import that started earlier and committed later counts too.
    set(
        &pool,
        "UPDATE master_imports SET finished_at = now() + interval '1 hour', committed = true
         WHERE NOT committed",
    )
    .await;
    assert_eq!(round().await, committed(3));
    assert_eq!(round().await, committed(0));
}

#[sqlx::test(migrations = "../../migrations")]
async fn without_a_work_only_full_names_of_three_characters_are_found(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    let hoshino = character(&pool, &work, "星野灯子").await;
    set(
        &pool,
        &format!("UPDATE characters SET given_name = '灯子' WHERE id = '{hoshino}'"),
    )
    .await;
    character(&pool, &work, "澪奈").await;
    character(&pool, &work, "ユイナ").await;
    group(&pool, &work, "流星楽団", &[&hoshino]).await;
    let full = product(&pool, "", "缶バッジ", "星野灯子 澪奈 ユイナ").await;
    let parts = product(&pool, "", "缶バッジ", "灯子 流星楽団").await;
    make(&pool, &full).await;
    make(&pool, &parts).await;
    assert_eq!(names(&pool, &full).await, ["ユイナ", "星野灯子"]);
    assert!(saved(&pool, &parts).await.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn names_are_read_again_after_an_import(pool: PgPool) {
    let import = "INSERT INTO master_imports (finished_at, committed) VALUES (now(), true)";
    let work = work(&pool, "作品甲").await;
    character(&pool, &work, "星野灯子").await;
    set(&pool, import).await;
    let product = product(&pool, "", "缶バッジ", "星野灯子と月島澪奈").await;
    let mut generator = generator(&pool);
    generate_outdated(&mut generator).await.unwrap();
    assert_eq!(names(&pool, &product).await, ["星野灯子"]);
    character(&pool, &work, "月島澪奈").await;
    set(&pool, import).await;
    generate_outdated(&mut generator).await.unwrap();
    assert_eq!(names(&pool, &product).await.len(), 2);
}

/// (start, end, on a boundary, Latin) of each hit of the one name in the text, by its place.
async fn hits(pool: &PgPool, name: &str, text: &str) -> Vec<(usize, usize, usize, bool, bool)> {
    let work = work(pool, "無関係の題").await;
    character(pool, &work, name).await;
    let product = product(pool, &work, "無題", text).await;
    let material = load_material(&mut generator(pool), &product).await.unwrap();
    let mut hits: Vec<_> = material
        .hits
        .iter()
        .map(|hit| {
            assert_eq!(hit.term, name);
            let span = hit.span;
            (span.line, span.start, span.end, hit.on_boundary, hit.latin)
        })
        .collect();
    hits.sort_unstable();
    hits
}

#[sqlx::test(migrations = "../../migrations")]
async fn places_and_boundaries_are_judged_on_the_line_as_it_was(pool: PgPool) {
    // Every occurrence, overlapping ones too, line by line.
    let found = hits(&pool, "ああ", "あああ\nあ\nあ").await;
    let places: Vec<_> = found.iter().map(|hit| (hit.0, hit.1, hit.2)).collect();
    assert_eq!(places, [(0, 0, 2), (0, 1, 3)]);
    // White space is a boundary, though it is gone from the positions.
    let found = hits(&pool, "miku", "Ｍｉｋｕ snow　xmiku miku2").await;
    let expected = [
        (0, 0, 4, true, true),
        (0, 9, 13, false, true),
        (0, 13, 17, false, true),
    ];
    assert_eq!(found, expected);
    // Sudachi's words: a name that is a word, and one inside a word.
    assert_eq!(
        hits(&pool, "花", "花が咲く").await,
        [(0, 0, 1, true, false)]
    );
    assert_eq!(
        hits(&pool, "ッジ", "缶バッジ").await,
        [(0, 2, 4, false, false)]
    );
    // One character that lower case makes two of is not cut in half.
    assert_eq!(hits(&pool, "i", "İ").await, [(0, 0, 1, false, true)]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn the_longest_text_is_read(pool: PgPool) {
    let text = format!("{}花", "亜".repeat(19_999));
    let found = hits(&pool, "花", &text).await;
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].1, found[0].2), (19_999, 20_000));
}

#[sqlx::test(migrations = "../../migrations")]
async fn part_of_a_works_name_or_nickname_is_dropped(pool: PgPool) {
    let work = work(&pool, "涼風ハルカの日々").await;
    let query = format!("INSERT INTO work_nicknames VALUES ('{work}', 'ハルカ日和')");
    set(&pool, &query).await;
    let haruka = character(&pool, &work, "涼風ハルカ").await;
    let query = format!("UPDATE characters SET given_name = 'ハルカ' WHERE id = '{haruka}'");
    set(&pool, &query).await;
    let name = "涼風ハルカの日々 缶バッジ";
    let only_the_work = product(&pool, &work, name, "ハルカ日和より").await;
    let both = product(&pool, &work, name, "ハルカ の絵柄").await;
    make(&pool, &only_the_work).await;
    make(&pool, &both).await;
    assert!(saved(&pool, &only_the_work).await.is_empty());
    let expected = [row("涼風ハルカ", "ハルカ", "given_name", "detail")];
    assert_eq!(saved(&pool, &both).await, expected);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_making_that_was_overtaken_is_refused_and_made_again(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    character(&pool, &work, "星野灯子").await;
    character(&pool, &work, "月島澪奈").await;
    let rename = async |name: &str| {
        set(&pool, &format!("UPDATE products SET name = '{name}'")).await;
    };
    let product = product(&pool, &work, "無題", "").await;
    let (mut one, mut other) = (generator(&pool), generator(&pool));
    // What is saved before, what the first reads, and what the second reads and must be left.
    for (before, first, second) in [
        ("無題", "星野灯子", "月島澪奈"),
        ("星野灯子", "無題", "星野灯子 新"),
    ] {
        rename(before).await;
        make(&pool, &product).await;
        rename(first).await;
        let old = load_material(&mut one, &product).await.unwrap();
        rename(second).await;
        let new = load_material(&mut other, &product).await.unwrap();
        assert!(finish(&mut one, &product, &old).await);
        assert!(!finish(&mut other, &product, &new).await);
        let round = generate_outdated(&mut other).await.unwrap();
        assert_eq!((round.committed, round.failed), (1, 0));
        let expected = second.split(' ').next().unwrap();
        assert_eq!(names(&pool, &product).await, [expected]);
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_latin_name_may_hold_a_middle_dot(pool: PgPool) {
    let expected = [(0, 0, 5, true, true), (0, 6, 11, false, true)];
    assert_eq!(hits(&pool, "AB・CD", "AB・CD XAB・CDY").await, expected);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_reading_in_brackets_hides_no_name(pool: PgPool) {
    for text in ["凛（りん）のアクスタ", "絵柄は凛(リン)、他"] {
        let found = hits(&pool, "凛", text).await;
        assert!(found.iter().any(|hit| hit.3), "{text}: {found:?}");
        set(
            &pool,
            "TRUNCATE products, characters, works, offers, candidate_runs CASCADE",
        )
        .await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn no_line_end_is_crossed(pool: PgPool) {
    let text = "あ\u{2028}い\u{85}あ\u{b}い\nあい";
    assert_eq!(hits(&pool, "あい", text).await.len(), 1);
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_row_deleted_after_its_judgement_was_taken_back_is_made_again(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    character(&pool, &work, "星野灯子").await;
    let product = product(&pool, &work, "星野灯子", "").await;
    make(&pool, &product).await;
    let (mut one, mut other) = (generator(&pool), generator(&pool));
    set(&pool, "UPDATE products SET name = '無題'").await;
    let deletes = load_material(&mut one, &product).await.unwrap();
    set(&pool, JUDGE).await;
    set(&pool, "UPDATE products SET name = '星野灯子 新'").await;
    let keeps = load_material(&mut other, &product).await.unwrap();
    set(
        &pool,
        "UPDATE product_characters SET judgement = NULL, judged_at = NULL",
    )
    .await;
    assert!(finish(&mut one, &product, &deletes).await);
    assert!(!finish(&mut other, &product, &keeps).await);
    generate_outdated(&mut other).await.unwrap();
    assert_eq!(names(&pool, &product).await, ["星野灯子"]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn what_is_next_to_a_short_name_does_not_hide_it(pool: PgPool) {
    for (name, text) in [
        ("一花", "一花①"),
        ("百", "百2026"),
        ("ミク", "ミク---"),
        ("ミク", "ミク〜〜"),
        ("リン", "リンポスター"),
        ("ミク", "ミクカード"),
        ("レイ", "レイフィギュア"),
    ] {
        let found = hits(&pool, name, text).await;
        let end = name.chars().count();
        assert_eq!(found, [(0, 0, end, true, false)], "{text}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn a_name_does_not_start_inside_a_number(pool: PgPool) {
    assert_eq!(hits(&pool, "2号", "12号").await, [(0, 1, 3, false, false)]);
}

#[sqlx::test(migrations = "../../migrations")]
async fn numbered_names_are_all_found(pool: PgPool) {
    let work = work(&pool, "作品甲").await;
    let names_of = ["一花", "二乃", "三玖", "四葉", "五月", "七海"];
    for name in names_of {
        character(&pool, &work, name).await;
    }
    let text = "①一花 ②二乃 ③三玖 ④四葉 No.5五月 全6七海";
    let product = product(&pool, &work, "缶バッジ", text).await;
    make(&pool, &product).await;
    assert_eq!(names(&pool, &product).await.len(), names_of.len());
}

#[sqlx::test(migrations = "../../migrations")]
async fn manually_added_character_stays_unchanged_after_candidate_regeneration(pool: PgPool) {
    let w = work(&pool, "作品甲").await;
    let auto_char = character(&pool, &w, "星野灯子").await;
    let manual_char = character(&pool, &w, "天宮ひかり").await;
    let p = product(&pool, &w, "星野灯子 アクリルスタンド", "").await;
    make(&pool, &p).await;

    // Approve the auto candidate and insert a manually added character that never appears in text.
    sqlx::query(
        "UPDATE product_characters SET judgement = 'approved', judged_at = now()
         WHERE product_id = $1::text::uuid AND character_id = $2::text::uuid",
    )
    .bind(&p)
    .bind(&auto_char)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO product_characters (product_id, character_id, term, kind, field, judgement, judged_at, added_manually)
         VALUES ($1::text::uuid, $2::text::uuid, '天宮ひかり', 'full_name', 'detail', 'approved', now(), true)",
    )
    .bind(&p)
    .bind(&manual_char)
    .execute(&pool)
    .await
    .unwrap();

    // Change product name so neither character matches anymore, then regenerate candidates.
    set(&pool, "UPDATE products SET name = '無題のグッズ'").await;
    make(&pool, &p).await;

    let rows: Vec<(String, Option<String>, bool)> = sqlx::query_as(
        "SELECT c.name, pc.judgement, pc.added_manually
         FROM product_characters pc JOIN characters c ON c.id = pc.character_id
         WHERE pc.product_id = $1::text::uuid
         ORDER BY c.name",
    )
    .bind(&p)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            ("天宮ひかり".to_owned(), Some("approved".to_owned()), true),
            ("星野灯子".to_owned(), Some("approved".to_owned()), false),
        ]
    );
}
