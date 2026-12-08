use asset_tracker::config::Config;
use asset_tracker::{app, db};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt().init();

    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url, 5).await?;

    let listener = tokio::net::TcpListener::bind(config.listen_addr).await?;
    tracing::info!("listening on http://{}", config.listen_addr);
    axum::serve(listener, app(pool)).await?;
    Ok(())
}
