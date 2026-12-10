use asset_tracker::{app, db};
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use sqlx::SqlitePool;
use tower::ServiceExt;

async fn memory_pool() -> SqlitePool {
    db::connect("sqlite::memory:", 1).await.unwrap()
}

async fn get(pool: SqlitePool, uri: &str) -> axum::response::Response {
    app(pool)
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn migrations_create_tables() {
    let pool = memory_pool().await;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE '\\_%' ESCAPE '\\' \
         AND name NOT LIKE 'sqlite%' ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        [
            "accounts",
            "notifications_sent",
            "price_fetches",
            "prices",
            "snapshot_entries",
            "snapshot_holdings",
            "snapshots"
        ]
    );
}

#[tokio::test]
async fn foreign_keys_are_enforced() {
    let pool = memory_pool().await;
    let on: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(on, 1);

    sqlx::query("INSERT INTO snapshots (id, date) VALUES (1, '2026-03-31')")
        .execute(&pool)
        .await
        .unwrap();
    let orphan = sqlx::query(
        "INSERT INTO snapshot_entries (snapshot_id, account_id, amount) VALUES (1, 999, 0)",
    )
    .execute(&pool)
    .await;
    assert!(orphan.is_err(), "不存在的帳戶不應能寫入快照項目");
}

async fn insert_account(
    pool: &SqlitePool,
    name: &str,
    kind: &str,
    category: &str,
    status: &str,
    closed_at: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts (name, kind, category, status, created_at, closed_at) \
         VALUES (?, ?, ?, ?, '2026-03-01', ?)",
    )
    .bind(name)
    .bind(kind)
    .bind(category)
    .bind(status)
    .bind(closed_at)
    .execute(pool)
    .await
    .map(|_| ())
}

#[tokio::test]
async fn account_constraints() {
    let pool = memory_pool().await;

    insert_account(&pool, "甲銀行活存", "asset", "存款", "active", None)
        .await
        .unwrap();
    insert_account(
        &pool,
        "短債基金A",
        "asset",
        "投資",
        "closed",
        Some("2026-05-01"),
    )
    .await
    .unwrap();

    // 名稱不得重複
    assert!(
        insert_account(&pool, "甲銀行活存", "asset", "存款", "active", None)
            .await
            .is_err()
    );
    // 分類需與種類相符
    assert!(
        insert_account(&pool, "錯誤分類", "asset", "近期債務", "active", None)
            .await
            .is_err()
    );
    // 封存帳戶必須有封存月份，且晚於開立月份
    assert!(
        insert_account(&pool, "缺封存月份", "asset", "投資", "closed", None)
            .await
            .is_err()
    );
    assert!(insert_account(
        &pool,
        "封存太早",
        "asset",
        "投資",
        "closed",
        Some("2026-03-01")
    )
    .await
    .is_err());
    // 月份需存該月 1 號
    assert!(insert_account(
        &pool,
        "非月初",
        "asset",
        "投資",
        "closed",
        Some("2026-05-31")
    )
    .await
    .is_err());
}

#[tokio::test]
async fn amount_must_be_integer() {
    let pool = memory_pool().await;
    insert_account(&pool, "甲銀行活存", "asset", "存款", "active", None)
        .await
        .unwrap();
    sqlx::query("INSERT INTO snapshots (id, date) VALUES (1, '2026-03-31')")
        .execute(&pool)
        .await
        .unwrap();

    let fractional = sqlx::query(
        "INSERT INTO snapshot_entries (snapshot_id, account_id, amount) VALUES (1, 1, 1.5)",
    )
    .execute(&pool)
    .await;
    assert!(fractional.is_err());

    // 負數允許（例如信用卡溢繳）
    sqlx::query(
        "INSERT INTO snapshot_entries (snapshot_id, account_id, amount) VALUES (1, 1, -100)",
    )
    .execute(&pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn index_page_renders() {
    let res = get(memory_pool().await, "/").await;
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn static_files_are_served() {
    let pool = memory_pool().await;

    let css = get(pool.clone(), "/static/app.css").await;
    assert_eq!(css.status(), StatusCode::OK);
    assert_eq!(
        css.headers()[header::CONTENT_TYPE],
        "text/css; charset=utf-8"
    );

    let missing = get(pool, "/static/nope.js").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
