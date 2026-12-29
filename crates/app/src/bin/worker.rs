use std::time::{Duration, SystemTime};

use anyhow::{bail, ensure};
use rainbowshoes_app::config::WorkerConfig;
use rainbowshoes_app::db::{Db, ping};
use rainbowshoes_app::import::{ImportOutcome, Importer, import_masters};
use rainbowshoes_app::masters::fetch::Sources;
use rainbowshoes_app::masters::http::PoliteClient;
use rainbowshoes_app::runtime;
use rainbowshoes_app::schedule::{Due, Schedule, due};
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// The container healthcheck reads this file's age.
const HEARTBEAT: &str = "/tmp/worker-heartbeat";
/// The rest after each query; heavy ones get five of these.
const PAUSE: Duration = Duration::from_secs(1);

#[tokio::main(worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    runtime::init_logging();
    let config = WorkerConfig::from_env()?;
    let db = Db::connect_lazy(&config.database_url)?;
    match arguments[..] {
        [] => run(db).await,
        ["import-masters"] => import_once(db).await,
        _ => bail!("usage: worker [import-masters]"),
    }
}

/// `worker import-masters`: one run, exiting with an error unless it committed.
async fn import_once(db: Db) -> anyhow::Result<()> {
    db.migrate().await?;
    let mut importer = Importer::new(db, Sources::public(), PAUSE)?;
    tokio::select! {
        () = runtime::shutdown_signal() => bail!("the import was interrupted; nothing was saved"),
        outcome = import_masters(&mut importer) => {
            ensure!(
                matches!(outcome, ImportOutcome::Committed),
                "the import failed; see the log above"
            );
            Ok(())
        }
    }
}

/// Keeps the heartbeat and imports the masters when they are due.
async fn run(db: Db) -> anyhow::Result<()> {
    tracing::info!("Worker started");
    let shutdown = runtime::shutdown_signal();
    tokio::pin!(shutdown);
    let mut interval = tokio::time::interval(Duration::from_secs(15));
    let mut schedule = Schedule::default();
    let mut import: Option<JoinHandle<bool>> = None;
    loop {
        tokio::select! {
            () = &mut shutdown => {
                // Aborting drops the import's transaction, which rolls it back.
                if let Some(task) = import {
                    task.abort();
                }
                return Ok(());
            }
            _ = interval.tick() => {}
        }
        if !ping(&db).await {
            tracing::warn!("The database is unreachable");
            continue;
        }
        tokio::fs::write(HEARTBEAT, b"").await?;
        if let Some(task) = import.take_if(|task| task.is_finished()) {
            // A task that panicked counts as a failure; the panic is already on stderr.
            schedule.finished(task.await.unwrap_or(false), Instant::now());
        }
        if import.is_none() && schedule.may_check(Instant::now()) {
            match db.last_masters_import().await {
                Ok(last) => {
                    if is_due(due(last, SystemTime::now())).await {
                        import = Some(tokio::spawn(import_task(db.clone())));
                    } else {
                        schedule.checked(Instant::now());
                    }
                }
                // Asked again at the next tick: at a first deploy the api may still be migrating.
                Err(error) => tracing::warn!(%error, "Reading the last import failed"),
            }
        }
    }
}

/// Asks about the dump only when the age of the last import leaves it open.
async fn is_due(due: Due) -> bool {
    let after = match due {
        Due::Now => return true,
        Due::NotYet => return false,
        Due::IfDumpChangedAfter(time) => time,
    };
    let modified = async {
        let client = PoliteClient::new(PAUSE)?;
        client.last_modified(&Sources::public().dump).await
    };
    match modified.await {
        Ok(modified) => modified > after,
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "Asking about the dump failed");
            false
        }
    }
}

async fn import_task(db: Db) -> bool {
    match Importer::new(db, Sources::public(), PAUSE) {
        Ok(mut importer) => matches!(
            import_masters(&mut importer).await,
            ImportOutcome::Committed
        ),
        Err(error) => {
            tracing::error!(error = %format!("{error:#}"), "Setting up the import failed");
            false
        }
    }
}
