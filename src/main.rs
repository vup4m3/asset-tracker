use asset_tracker::config::{sqlite_file_path, Config};
use asset_tracker::{app_with_backups, db};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt().init();

    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url, 5).await?;

    let listener = tokio::net::TcpListener::bind(config.listen_addr).await?;
    tracing::info!("listening on http://{}", config.listen_addr);
    let backup_prefix = sqlite_file_path(&config.database_url);
    axum::serve(listener, app_with_backups(pool, backup_prefix)).await?;
    Ok(())
}
