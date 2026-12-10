//! 推播提醒：送到本機假的 ntfy 伺服器，檢查內容、防重複與失敗重試（不連外網）。
mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use asset_tracker::domain::month::TAIPEI_UTC_OFFSET_SECS;
use asset_tracker::domain::time::LocalDateTime;
use asset_tracker::notify::run_at;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post as route_post;
use common::{get, pool, post};
use sqlx::SqlitePool;

#[derive(Clone, Default)]
struct Inbox {
    received: Arc<Mutex<Vec<(String, String)>>>,
    fail: Arc<AtomicBool>,
}

/// 啟動假的 ntfy：記下 (Title 標頭, 內文)；`fail` 為真時回 500。
async fn fake_ntfy() -> (String, Inbox) {
    let inbox = Inbox::default();
    let state = inbox.clone();
    let app = axum::Router::new().route(
        "/topic",
        route_post(move |headers: HeaderMap, body: String| {
            let state = state.clone();
            async move {
                if state.fail.load(Ordering::SeqCst) {
                    return StatusCode::INTERNAL_SERVER_ERROR;
                }
                let title = headers
                    .get("Title")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                state.received.lock().unwrap().push((title, body));
                StatusCode::OK
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/topic"), inbox)
}

fn at(unix: i64) -> LocalDateTime {
    LocalDateTime::from_unix_secs(unix, TAIPEI_UTC_OFFSET_SECS)
}
/// 2026-12-12 09:10（台北）
const DEC_12_0910: i64 = 1_797_037_800;
/// 2026-12-12 08:59
const DEC_12_0859: i64 = 1_797_037_140;
/// 2026-12-31 20:30
const DEC_31_2030: i64 = 1_798_720_200;

async fn card(pool: &SqlitePool, due_day: &str) {
    let (s, body, _) = post(
        pool,
        "/accounts",
        &[
            ("name", "信用卡"),
            ("category", "short-term-debt"),
            ("institution", ""),
            ("opened", "2026-01"),
            ("symbol", ""),
            ("rate", ""),
            ("payment", ""),
            ("due_day", due_day),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
}

fn decode_title(raw: &str) -> String {
    // =?UTF-8?B?…?=
    let b64 = raw
        .strip_prefix("=?UTF-8?B?")
        .and_then(|r| r.strip_suffix("?="))
        .expect("RFC 2047");
    let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Vec::new();
    for c in b64.bytes().filter(|&c| c != b'=') {
        bits = (bits << 6) | table.iter().position(|&t| t == c).unwrap() as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    String::from_utf8(out).unwrap()
}

#[tokio::test]
async fn sends_due_reminder_once() {
    let pool = pool().await;
    let (url, inbox) = fake_ntfy().await;
    card(&pool, "15").await;

    run_at(&pool, &url, at(DEC_12_0859)).await.unwrap();
    assert!(inbox.received.lock().unwrap().is_empty(), "09:00 前不送");

    run_at(&pool, &url, at(DEC_12_0910)).await.unwrap();
    run_at(&pool, &url, at(DEC_12_0910 + 3600)).await.unwrap();
    let received = inbox.received.lock().unwrap().clone();
    assert_eq!(received.len(), 1, "同一個繳款日只送一次");
    assert_eq!(decode_title(&received[0].0), "繳款提醒：信用卡");
    assert_eq!(received[0].1, "信用卡 的繳款日是 2026-12-15（3 天後）。");

    let (_, body) = get(&pool, "/data").await;
    assert!(body.contains("<td>繳款提醒：信用卡</td>"), "{body}");
    assert!(body.contains("未設定。設定環境變數 <code>NOTIFY_URL</code>"));
}

#[tokio::test]
async fn retries_failed_snapshot_reminder_next_hour() {
    let pool = pool().await;
    let (url, inbox) = fake_ntfy().await;
    inbox.fail.store(true, Ordering::SeqCst);
    run_at(&pool, &url, at(DEC_31_2030)).await.unwrap();
    assert!(inbox.received.lock().unwrap().is_empty());

    inbox.fail.store(false, Ordering::SeqCst);
    run_at(&pool, &url, at(DEC_31_2030 + 3600)).await.unwrap();
    run_at(&pool, &url, at(DEC_31_2030 + 3600 + 60))
        .await
        .unwrap();
    let received = inbox.received.lock().unwrap().clone();
    assert_eq!(received.len(), 1);
    assert_eq!(decode_title(&received[0].0), "2026-12 還沒有快照");

    // 本月已有快照：不送
    let pool = common::pool().await;
    common::snapshot(&pool, "2026-12-31", &[]).await;
    run_at(&pool, &url, at(DEC_31_2030)).await.unwrap();
    assert_eq!(inbox.received.lock().unwrap().len(), 1);
}
