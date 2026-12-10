//! prices 與 price_fetches 資料表。

use std::collections::HashMap;

use sqlx::SqlitePool;

use crate::domain::month::Month;

/// 一筆收盤價（`price` 單位依標的，台股為分）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    pub symbol: String,
    /// `YYYY-MM-DD`
    pub date: String,
    pub price: i64,
}

/// 價格來源的抓取狀態。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FetchStatus {
    pub last_date: Option<String>,
    pub last_success_at: Option<String>,
    pub last_attempt_at: Option<String>,
    pub last_error: Option<String>,
}

/// 要抓價格的標的：未封存帳戶設定的代號。
pub async fn tracked_symbols(pool: &SqlitePool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT symbol AS "symbol!" FROM accounts
           WHERE symbol IS NOT NULL AND status = 'active' ORDER BY symbol"#
    )
    .fetch_all(pool)
    .await
}

/// 寫入收盤價；同一標的同一天已有則覆寫。
pub async fn upsert(pool: &SqlitePool, quotes: &[Quote]) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    for q in quotes {
        sqlx::query!(
            "INSERT INTO prices (symbol, date, price) VALUES (?, ?, ?)
             ON CONFLICT (symbol, date) DO UPDATE SET price = excluded.price",
            q.symbol,
            q.date,
            q.price
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// 各標的在某月份內最晚一天的收盤價：代號 → (日期, 價格)。
pub async fn latest_in_month(
    pool: &SqlitePool,
    month: Month,
) -> Result<HashMap<String, (String, i64)>, sqlx::Error> {
    let first = month.first_day();
    let last = month.last_day();
    let rows = sqlx::query!(
        r#"SELECT p.symbol, p.date, p.price FROM prices p
           WHERE p.date BETWEEN ?1 AND ?2
             AND p.date = (SELECT MAX(date) FROM prices
                           WHERE symbol = p.symbol AND date BETWEEN ?1 AND ?2)"#,
        first,
        last
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.symbol, (r.date, r.price)))
        .collect())
}

pub async fn status(pool: &SqlitePool, source: &str) -> Result<FetchStatus, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT last_date, last_success_at, last_attempt_at, last_error
         FROM price_fetches WHERE source = ?",
        source
    )
    .fetch_optional(pool)
    .await?;
    Ok(row
        .map(|r| FetchStatus {
            last_date: r.last_date,
            last_success_at: r.last_success_at,
            last_attempt_at: r.last_attempt_at,
            last_error: r.last_error,
        })
        .unwrap_or_default())
}

/// 記錄一次成功的抓取；`last_date` 為抓到的最新價格日期。
pub async fn record_success(
    pool: &SqlitePool,
    source: &str,
    at: &str,
    last_date: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO price_fetches (source, last_date, last_success_at, last_attempt_at, last_error)
         VALUES (?1, ?2, ?3, ?3, NULL)
         ON CONFLICT (source) DO UPDATE SET
             last_date = COALESCE(excluded.last_date, last_date),
             last_success_at = excluded.last_success_at,
             last_attempt_at = excluded.last_attempt_at,
             last_error = NULL",
        source,
        last_date,
        at
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// 記錄一次失敗的抓取。
pub async fn record_failure(
    pool: &SqlitePool,
    source: &str,
    at: &str,
    error: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO price_fetches (source, last_attempt_at, last_error) VALUES (?1, ?2, ?3)
         ON CONFLICT (source) DO UPDATE SET
             last_attempt_at = excluded.last_attempt_at,
             last_error = excluded.last_error",
        source,
        at,
        error
    )
    .execute(pool)
    .await?;
    Ok(())
}
