//! 推播提醒：設定 `NOTIFY_URL`（ntfy 相容）時，每個整點檢查一次該送的通知（`domain::notify`），
//! 以 POST 純文字送出、標題放在 `Title` 標頭；成功才記到 `notifications_sent`，失敗下個整點重試。

use sqlx::SqlitePool;

use crate::db;
use crate::domain::month::Month;
use crate::domain::notify::{header_value, pending, Notification};
use crate::domain::time::LocalDateTime;
use crate::http::{self, now_iso, now_local};

/// 送出一則通知（阻塞式，請在 `spawn_blocking` 中呼叫）。
fn post(url: &str, n: &Notification) -> Result<(), String> {
    http::agent()
        .post(url)
        .header("Title", header_value(&n.title))
        .header("Content-Type", "text/plain; charset=utf-8")
        .send(n.body.as_str())
        .map(|_| ())
        .map_err(|e| format!("{e}"))
}

/// 檢查並送出 `now`（台北時間）該送、還沒送過的通知。
pub async fn run_at(pool: &SqlitePool, url: &str, now: LocalDateTime) -> Result<(), sqlx::Error> {
    let Some(month) = Month::new(now.year, now.month) else {
        return Ok(());
    };
    let accounts = db::accounts::list(pool).await?;
    let has_snapshot = db::snapshots::find(pool, month).await?.is_some();
    for n in pending(now, &accounts, has_snapshot) {
        if db::notifications::was_sent(pool, n.kind, &n.target, &n.date).await? {
            continue;
        }
        let (url, job) = (url.to_string(), n.clone());
        let result = tokio::task::spawn_blocking(move || post(&url, &job))
            .await
            .map_err(|e| format!("送出工作中斷：{e}"))
            .and_then(|r| r);
        match result {
            Ok(()) => {
                db::notifications::record(pool, n.kind, &n.target, &n.date, &now_iso(), &n.title)
                    .await?;
                tracing::info!("已送出提醒：{}", n.title);
            }
            Err(e) => tracing::warn!("提醒送出失敗（下個整點重試）：{}：{e}", n.title),
        }
    }
    Ok(())
}

/// 背景排程：啟動時檢查一次，之後每個整點檢查。
pub fn spawn(pool: SqlitePool, url: String) {
    tokio::spawn(async move {
        loop {
            if let Err(e) = run_at(&pool, &url, now_local()).await {
                tracing::warn!("提醒排程：資料庫錯誤：{e}");
            }
            tokio::time::sleep(http::until_next_hour()).await;
        }
    });
}
