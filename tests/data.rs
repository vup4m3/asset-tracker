mod common;

use asset_tracker::app_with_backups;
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use common::{create, get, import_excel, pool, post, send};
use serde_json::Value;
use sqlx::SqlitePool;
use tower::ServiceExt;

const BOUNDARY: &str = "----asset-tracker-test";

fn upload_request(content: &str) -> Request<Body> {
    let body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"backup.json\"\r\n\
         Content-Type: application/json\r\n\r\n{content}\r\n--{BOUNDARY}--\r\n"
    );
    Request::post("/data/import")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from(body))
        .unwrap()
}

async fn upload(pool: &SqlitePool, content: &str) -> (StatusCode, String) {
    let (s, b, _) = send(pool, upload_request(content)).await;
    (s, b)
}

async fn export_json(pool: &SqlitePool) -> (String, Value) {
    let (s, body) = get(pool, "/data/export.json").await;
    assert_eq!(s, StatusCode::OK);
    let mut v: Value = serde_json::from_str(&body).unwrap();
    v.as_object_mut().unwrap().remove("exported_at");
    (body, v)
}

async fn counts(pool: &SqlitePool) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM accounts), (SELECT COUNT(*) FROM snapshots),
                (SELECT COUNT(*) FROM snapshot_entries)",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn export_then_import_round_trips() {
    let source = pool().await;
    import_excel(&source).await;
    let (json, exported) = export_json(&source).await;
    assert_eq!(exported["format"], "asset-tracker");
    assert_eq!(exported["version"], 2);
    assert_eq!(exported["accounts"].as_array().unwrap().len(), 10);

    let target = pool().await;
    create(&target, "要被取代的帳戶", "deposit", "2026-01").await;

    // 預覽：尚未寫入
    let (s, body) = upload(&target, &json).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(body.contains("10 個帳戶（其中 1 個已封存）、5 張快照"));
    assert!(body.contains("目前有 1 個帳戶、0 張快照"));
    assert!(body.contains("331,995"), "2026-07 淨資產");
    assert_eq!(counts(&target).await, (1, 0, 0));

    // 確認匯入
    let (s, _, res) = post(
        &target,
        "/data/import/confirm",
        &[("backup", &json), ("confirm", "on")],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert!(res.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .starts_with("/data?imported=1"));
    assert_eq!(counts(&target).await, counts(&source).await);

    let (_, reexported) = export_json(&target).await;
    assert_eq!(reexported, exported, "匯出 → 匯入 → 匯出應完全相同");

    let (_, view) = get(&target, "/snapshots/2026-07").await;
    assert!(view.contains("567,135"));
    let (_, accounts) = get(&target, "/accounts").await;
    assert!(!accounts.contains("要被取代的帳戶"));
}

#[tokio::test]
async fn invalid_uploads_leave_data_untouched() {
    let pool = pool().await;
    import_excel(&pool).await;
    let before = counts(&pool).await;
    let (json, _) = export_json(&pool).await;

    for (content, message) in [
        ("not json", "不是有效的備份檔"),
        (
            r#"{"format":"other","version":1,"accounts":[],"snapshots":[]}"#,
            "不是 asset-tracker 的備份檔",
        ),
        (
            &json.replacen("\"甲銀行活存\"", "\"甲銀行活存X\"", 1),
            "不存在的帳戶「甲銀行活存」",
        ),
        (
            &json.replace("\"version\": 2", "\"version\": 9"),
            "不支援的備份版本 9",
        ),
        ("", "請選擇要匯入的備份檔"),
    ] {
        let (s, body) = upload(&pool, content).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{message}");
        assert!(body.contains(message), "{message}: {body}");
        assert!(body.contains("目前資料未變動") || content.is_empty());
    }

    // 確認時沒勾選
    let (s, body, _) = post(&pool, "/data/import/confirm", &[("backup", &json)]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("請勾選確認後再匯入"));

    // 確認時內容被竄改成不合法
    let (s, _, _) = post(
        &pool,
        "/data/import/confirm",
        &[("backup", "{}"), ("confirm", "on")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    assert_eq!(counts(&pool).await, before);
}

#[tokio::test]
async fn backs_up_current_data_before_import() {
    let pool = pool().await;
    import_excel(&pool).await;
    let (json, _) = export_json(&pool).await;

    let dir = std::env::temp_dir().join(format!("asset-tracker-backup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let prefix = dir.join("asset.db");
    let app = app_with_backups(pool.clone(), Some(prefix.clone()));

    let body = format!(
        "backup={}&confirm=on",
        common::encode(&[("x", &json)]).trim_start_matches("x=")
    );
    let req = Request::post("/data/import/confirm")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let location = res.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_string();
    let _ = to_bytes(res.into_body(), usize::MAX).await;

    let backups: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().contains("asset.db.backup-"))
        .collect();
    assert_eq!(backups.len(), 1, "{backups:?}");
    assert!(location.contains("backup="), "{location}");
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&backups[0]).unwrap()).unwrap();
    assert_eq!(saved["accounts"].as_array().unwrap().len(), 10);
    std::fs::remove_dir_all(&dir).unwrap();

    let (s, page) = get(&pool, &location).await;
    assert_eq!(s, StatusCode::OK);
    assert!(page.contains("匯入完成"));
    assert!(page.contains("asset.db.backup-"));
}

#[tokio::test]
async fn csv_export_for_spreadsheets() {
    let pool = pool().await;
    import_excel(&pool).await;
    let res = app_with_backups(pool.clone(), None)
        .oneshot(
            Request::get("/data/export.csv")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()[header::CONTENT_TYPE],
        "text/csv; charset=utf-8"
    );
    let disposition = res.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        disposition.starts_with("attachment; filename=\"asset-tracker-")
            && disposition.ends_with(".csv\"")
    );
    let body = String::from_utf8(
        to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();

    assert!(body.starts_with("\u{feff}月份,種類,分類,帳戶,機構,金額\r\n"));
    let (_, _, entries) = counts(&pool).await;
    assert_eq!(body.lines().count() as i64, entries + 1);
    assert!(body.contains("2026-07,債務,長期債務,信用貸款,,193760\r\n"));
    assert!(body.contains("2026-04,資產,投資,短債基金A,,51036\r\n"));
}

#[tokio::test]
async fn data_page_renders() {
    let pool = pool().await;
    let (s, body) = get(&pool, "/data").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("href=\"/data/export.json\""));
    assert!(body.contains("enctype=\"multipart/form-data\""));
}
