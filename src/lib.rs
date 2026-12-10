//! asset-tracker：個人資產與債務的每月記錄。

pub mod config;
pub mod db;
pub mod domain;
pub mod error;
pub mod http;
pub mod notify;
pub mod prices;
pub mod routes;

use std::path::PathBuf;

use sqlx::SqlitePool;

/// 所有 handler 共用的狀態。
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    /// 匯入前自動備份的檔名前綴（例：`/srv/asset.db`，備份為 `/srv/asset.db.backup-….json`）；
    /// `None` 表示不寫備份檔（記憶體資料庫、測試）。
    pub backup_prefix: Option<PathBuf>,
    /// 是否在背景抓收盤價（只用於顯示狀態；排程在 `main` 啟動）
    pub price_fetch: bool,
    /// 推播提醒送到哪個主機（`NOTIFY_URL` 的主機部分，只用於顯示）；`None` 表示不推播
    pub notify_host: Option<String>,
}

/// 組出完整的 router（不寫匯入前備份檔）。
pub fn app(pool: SqlitePool) -> axum::Router {
    app_with_backups(pool, None)
}

/// 組出完整的 router；匯入前把目前資料備份到 `backup_prefix` 旁。不抓收盤價。
pub fn app_with_backups(pool: SqlitePool, backup_prefix: Option<PathBuf>) -> axum::Router {
    app_with_state(AppState {
        pool,
        backup_prefix,
        price_fetch: false,
        notify_host: None,
    })
}

pub fn app_with_state(state: AppState) -> axum::Router {
    routes::router().with_state(state)
}
