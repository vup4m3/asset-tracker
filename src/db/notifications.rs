//! notifications_sent 資料表：已送出的推播提醒。

use sqlx::SqlitePool;

pub async fn was_sent(
    pool: &SqlitePool,
    kind: &str,
    target: &str,
    date: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM notifications_sent WHERE kind = ? AND target = ? AND date = ?)
           AS "sent!: bool""#,
        kind,
        target,
        date
    )
    .fetch_one(pool)
    .await
}

pub async fn record(
    pool: &SqlitePool,
    kind: &str,
    target: &str,
    date: &str,
    sent_at: &str,
    title: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT OR IGNORE INTO notifications_sent (kind, target, date, sent_at, title)
         VALUES (?, ?, ?, ?, ?)",
        kind,
        target,
        date,
        sent_at,
        title
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// 最近送出的通知：(送出時間, 標題)，新的在前。
pub async fn recent(pool: &SqlitePool, limit: i64) -> Result<Vec<(String, String)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT sent_at, title FROM notifications_sent ORDER BY sent_at DESC LIMIT ?",
        limit
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|r| (r.sent_at, r.title))
    .collect())
}
