use asset_tracker::config::{notify_host, sqlite_file_path, Config};
use asset_tracker::{app_with_state, db, notify, prices, AppState};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt().init();

    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url, 5).await?;

    let listener = tokio::net::TcpListener::bind(config.listen_addr).await?;
    tracing::info!("listening on http://{}", config.listen_addr);
    if config.price_fetch {
        prices::spawn(pool.clone());
    } else {
        tracing::info!("PRICE_FETCH=off：不抓收盤價");
    }
    if let Some(url) = &config.notify_url {
        notify::spawn(pool.clone(), url.clone());
    }
    let state = AppState {
        pool: pool.clone(),
        backup_prefix: sqlite_file_path(&config.database_url),
        price_fetch: config.price_fetch,
        notify_host: config.notify_url.as_deref().and_then(notify_host),
    };
    axum::serve(listener, app_with_state(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    pool.close().await;
    tracing::info!("stopped");
    Ok(())
}

/// Ctrl-C 或 SIGTERM（`docker stop`、systemd）：停止接受新連線，處理完進行中的請求後結束。
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::warn!("無法監聽 Ctrl-C：{e}");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(e) => {
                tracing::warn!("無法監聽 SIGTERM：{e}");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("收到停止訊號，正在關閉");
}
