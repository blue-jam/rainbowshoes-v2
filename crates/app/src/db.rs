use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::schedule::History;

use vstd::prelude::*;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

verus! {

/// The connection pool. Verified code only passes it on to adapters.
// TRUSTED: the pool is opaque to Verus; nothing is assumed about it.
#[verifier::external_body]
#[verifier::external_derive]
#[derive(Clone)]
pub struct Db {
    pool: PgPool,
}

// TRUSTED: returns true only after PostgreSQL answered a query. Tested in tests/health.rs.
#[verifier::external_body]
pub async fn ping(db: &Db) -> bool {
    sqlx::query_scalar!("SELECT 1").fetch_one(&db.pool).await.is_ok()
}

} // verus!

impl Db {
    /// For tests, which get their own database from `sqlx::test`.
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    /// For the adapters in this crate.
    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Creates a pool that connects when first used.
    pub fn connect_lazy(url: &str) -> anyhow::Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(3))
            .connect_lazy(url)?;
        Ok(Self { pool })
    }

    /// What is recorded about earlier imports of the masters.
    pub async fn import_history(&self) -> anyhow::Result<History> {
        Ok(crate::masters::store::history(&self.pool).await?)
    }

    /// Lets a stopped crawl run again. Returns whether it was stopped.
    pub async fn resume_crawl(&self, site: &str) -> anyhow::Result<bool> {
        Ok(crate::shops::store::resume(&self.pool, site).await?)
    }

    /// Lets the products whose pages were given up be tried again. Returns how many.
    pub async fn retry_details(&self, site: &str) -> anyhow::Result<u64> {
        Ok(crate::shops::store::retry_details(&self.pool, site).await?)
    }

    /// How many products' candidates are out of date.
    pub async fn outdated_candidates(&self) -> anyhow::Result<usize> {
        let products = crate::candidates::outdated_products(self).await?.len();
        tracing::info!(
            products,
            "Looked for products whose candidates are out of date"
        );
        Ok(products)
    }

    pub async fn migrate(&self) -> anyhow::Result<()> {
        tracing::info!(
            migrations = MIGRATOR.iter().count(),
            "Applying database migrations"
        );
        match MIGRATOR.run(&self.pool).await {
            Ok(()) => {
                tracing::info!("Database migrations committed");
                Ok(())
            }
            Err(error) => {
                tracing::error!(%error, "Database migrations failed");
                Err(error.into())
            }
        }
    }
}
