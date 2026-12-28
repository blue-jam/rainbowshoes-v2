use std::time::Duration;

use rainbowshoes_app::config::WorkerConfig;
use rainbowshoes_app::db::{Db, ping};
use rainbowshoes_app::runtime;

/// The container healthcheck reads this file's age.
const HEARTBEAT: &str = "/tmp/worker-heartbeat";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::init_logging();
    let config = WorkerConfig::from_env()?;
    let db = Db::connect_lazy(&config.database_url)?;
    tracing::info!("Worker started; it has no jobs yet");

    let shutdown = runtime::shutdown_signal();
    tokio::pin!(shutdown);
    let mut interval = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            () = &mut shutdown => return Ok(()),
            _ = interval.tick() => {
                if ping(&db).await {
                    tokio::fs::write(HEARTBEAT, b"").await?;
                } else {
                    tracing::warn!("The database is unreachable");
                }
            }
        }
    }
}
