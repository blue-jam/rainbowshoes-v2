use std::time::Duration;

use anyhow::{bail, ensure};
use rainbowshoes_app::config::WorkerConfig;
use rainbowshoes_app::db::{Db, ping};
use rainbowshoes_app::import::{ImportOutcome, Importer, run_import};
use rainbowshoes_app::masters::fetch::Sources;
use rainbowshoes_app::masters::http::PoliteClient;
use rainbowshoes_app::runtime;
use rainbowshoes_app::schedule::{Schedule, due, is_due};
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
    let mut sources = Sources::public();
    if let Some(dump) = config.dump_url {
        tracing::warn!(dump, "Reading the Wikipedia dump from elsewhere");
        sources.dump = dump;
    }
    match arguments[..] {
        [] => run(db, sources).await,
        ["import-masters"] => import_once(db, sources).await,
        _ => bail!("usage: worker [import-masters]"),
    }
}

/// `worker import-masters`: one run at once, exiting with an error unless it committed.
async fn import_once(db: Db, sources: Sources) -> anyhow::Result<()> {
    db.migrate().await?;
    let mut importer = Importer::new(db, sources, PAUSE)?;
    tokio::select! {
        () = runtime::shutdown_signal() => bail!("the import was interrupted; nothing was saved"),
        outcome = run_import(&mut importer) => {
            ensure!(
                matches!(outcome?, ImportOutcome::Committed),
                "the import failed; see the log above"
            );
            Ok(())
        }
    }
}

/// Keeps the heartbeat and imports the masters when they are due.
async fn run(db: Db, sources: Sources) -> anyhow::Result<()> {
    tracing::info!("Worker started");
    let shutdown = runtime::shutdown_signal();
    tokio::pin!(shutdown);
    let mut interval = tokio::time::interval(Duration::from_secs(15));
    let mut schedule = Schedule::default();
    let client = PoliteClient::new(PAUSE)?;
    let mut import: Option<JoinHandle<Option<bool>>> = None;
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
            match task.await.unwrap_or(Some(false)) {
                Some(committed) => schedule.finished(committed, Instant::now()),
                // Nothing was fetched: ask again in an hour.
                None => schedule.checked(Instant::now()),
            }
        }
        if import.is_none() && schedule.may_check(Instant::now()) {
            match db.import_history().await {
                Ok(history) => {
                    let asked = is_due(due(&history), &client, &sources.dump);
                    let is_due = tokio::select! {
                        // Nothing is running that would need aborting.
                        () = &mut shutdown => return Ok(()),
                        is_due = asked => is_due,
                    };
                    if is_due {
                        import = Some(tokio::spawn(import_task(db.clone(), sources.clone())));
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

/// Whether the run committed; `None` if it couldn't start.
async fn import_task(db: Db, sources: Sources) -> Option<bool> {
    let mut importer = match Importer::new(db, sources, PAUSE) {
        Ok(importer) => importer,
        Err(error) => {
            tracing::error!(error = %format!("{error:#}"), "Setting up the import failed");
            return Some(false);
        }
    };
    match run_import(&mut importer).await {
        Ok(outcome) => Some(matches!(outcome, ImportOutcome::Committed)),
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "The import didn't start");
            None
        }
    }
}
