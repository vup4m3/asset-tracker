//! 整合測試共用的輔助函式。
#![allow(dead_code)]

pub mod acceptance;

use std::collections::HashMap;

use asset_tracker::domain::account::{AccountFields, Category};
use asset_tracker::domain::month::Month;
use asset_tracker::domain::snapshot::SnapshotDraft;
use asset_tracker::{app, db};
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use axum::response::Response;
use sqlx::SqlitePool;
use tower::ServiceExt;

#[path = "../fixtures/sample_2026.rs"]
pub mod excel;

pub async fn pool() -> SqlitePool {
    db::connect("sqlite::memory:", 1).await.unwrap()
}

pub fn encode(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| {
            let v: String = v
                .bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                        (b as char).to_string()
                    }
                    _ => format!("%{b:02X}"),
                })
                .collect();
            format!("{k}={v}")
        })
        .collect::<Vec<_>>()
        .join("&")
}

pub async fn send(pool: &SqlitePool, req: Request<Body>) -> (StatusCode, String, Response<()>) {
    let res = app(pool.clone()).oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    let body = String::from_utf8(to_bytes(body, usize::MAX).await.unwrap().to_vec()).unwrap();
    (parts.status, body, Response::from_parts(parts, ()))
}

pub async fn get(pool: &SqlitePool, uri: &str) -> (StatusCode, String) {
    let (s, b, _) = send(pool, Request::get(uri).body(Body::empty()).unwrap()).await;
    (s, b)
}

pub async fn post(
    pool: &SqlitePool,
    uri: &str,
    fields: &[(&str, &str)],
) -> (StatusCode, String, Response<()>) {
    let req = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(encode(fields)))
        .unwrap();
    send(pool, req).await
}

pub async fn create(pool: &SqlitePool, name: &str, category: &str, opened: &str) -> i64 {
    let (status, body, _) = post(
        pool,
        "/accounts",
        &[
            ("name", name),
            ("category", category),
            ("institution", ""),
            ("opened", opened),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "{body}");
    sqlx::query_scalar("SELECT id FROM accounts WHERE name = ?")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// 建一張快照，並為指定帳戶寫入金額。
pub async fn snapshot(pool: &SqlitePool, date: &str, accounts: &[i64]) {
    let sid: i64 = sqlx::query_scalar("INSERT INTO snapshots (date) VALUES (?) RETURNING id")
        .bind(date)
        .fetch_one(pool)
        .await
        .unwrap();
    for a in accounts {
        sqlx::query(
            "INSERT INTO snapshot_entries (snapshot_id, account_id, amount) VALUES (?, ?, 100)",
        )
        .bind(sid)
        .bind(a)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn m(s: &str) -> Month {
    Month::parse(s).unwrap()
}

/// 依 fixture 建立帳戶與快照；最後一次出現早於最後一個月的帳戶，於下個月封存。
/// 回傳 (帳戶名稱 → id, 月份 → 快照 id)。
pub async fn import_excel(pool: &SqlitePool) -> (HashMap<&'static str, i64>, HashMap<Month, i64>) {
    let first = m(excel::MONTHS[0].0);
    let mut ids = HashMap::new();
    for &(name, category) in excel::ACCOUNTS {
        let fields = AccountFields {
            name: name.to_string(),
            category: Category::parse(category).unwrap(),
            institution: None,
            opened: first,
            symbol: None,
            debt: Default::default(),
        };
        ids.insert(name, db::accounts::insert(pool, &fields).await.unwrap());
    }

    let mut snapshots = HashMap::new();
    for &(month, entries) in excel::MONTHS {
        let draft = SnapshotDraft {
            note: None,
            amounts: entries
                .iter()
                .map(|&(name, amount)| (ids[name], amount))
                .collect(),
            ..Default::default()
        };
        let id = db::snapshots::create(pool, m(month), &draft).await.unwrap();
        snapshots.insert(m(month), id);
    }

    let last = m(excel::MONTHS.last().unwrap().0);
    for (&name, &id) in &ids {
        let last_seen = excel::MONTHS
            .iter()
            .filter(|(_, entries)| entries.iter().any(|&(n, _)| n == name))
            .map(|&(month, _)| m(month))
            .max()
            .unwrap();
        if last_seen < last {
            db::accounts::close(pool, id, last_seen.next())
                .await
                .unwrap();
        }
    }
    (ids, snapshots)
}
