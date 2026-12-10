//! 所有 SQL 都在這個模組底下，每個資料表一個子模組。

pub mod accounts;
pub mod backup;
pub mod notifications;
pub mod prices;
pub mod snapshots;

use std::str::FromStr;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

/// 開啟資料庫連線池（檔案不存在則建立、開啟外鍵），並套用所有 migration。
///
/// 記憶體資料庫（`sqlite::memory:`）每條連線各自獨立，測試時請傳 `max_connections = 1`。
pub async fn connect(url: &str, max_connections: u32) -> Result<SqlitePool, sqlx::Error> {
    let options = SqliteConnectOptions::from_str(url)?
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(max_connections)
        // 連線若被回收，記憶體資料庫就會消失
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_with(options)
        .await?;
    sqlx::migrate!().run(&pool).await?;
    Ok(pool)
}
