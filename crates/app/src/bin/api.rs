use rainbowshoes_app::config::ApiConfig;
use rainbowshoes_app::db::Db;
use rainbowshoes_app::{http, runtime};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    runtime::init_logging();
    let config = ApiConfig::from_env()?;
    let db = Db::connect_lazy(&config.database_url)?;
    db.migrate().await?;

    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    tracing::info!(address = %config.bind, "Listening");
    axum::serve(listener, http::router(db, config.admin_basic))
        .with_graceful_shutdown(runtime::shutdown_signal())
        .await?;
    Ok(())
}
