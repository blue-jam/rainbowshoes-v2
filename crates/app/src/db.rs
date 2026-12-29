use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::schedule::History;
use crate::shops::Target;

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

    /// The listing of a shop that is due now, if any.
    pub async fn next_crawl(&self, site: &str, limit: i32) -> anyhow::Result<Option<Target>> {
        Ok(crate::shops::store::next_target(&self.pool, site, limit).await?)
    }

    /// Lets a stopped crawl run again. Returns whether it was stopped.
    pub async fn resume_crawl(&self, site: &str) -> anyhow::Result<bool> {
        Ok(crate::shops::store::resume(&self.pool, site).await?)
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
