//! 收盤價：預填市值與抓取狀態（不連外網，價格直接寫入資料庫）。
mod common;

use asset_tracker::db;
use asset_tracker::db::prices::Quote;
use asset_tracker::{app_with_state, AppState};
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use common::{get, pool, post};
use sqlx::SqlitePool;
use tower::ServiceExt;

fn quote(symbol: &str, date: &str, price: i64) -> Quote {
    Quote {
        symbol: symbol.into(),
        date: date.into(),
        price,
    }
}

/// 台股ETF（0050）與活存，回傳台股ETF id。
async fn setup(pool: &SqlitePool) -> i64 {
    common::create(pool, "活存", "deposit", "2026-03").await;
    let (s, body, _) = post(
        pool,
        "/accounts",
        &[
            ("name", "台股ETF"),
            ("category", "investment"),
            ("institution", ""),
            ("opened", "2026-03"),
            ("symbol", "0050"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    sqlx::query_scalar("SELECT id FROM accounts WHERE symbol = '0050'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn tracked_symbols_are_active_accounts_with_symbol() {
    let pool = pool().await;
    let etf = setup(&pool).await;
    assert_eq!(db::prices::tracked_symbols(&pool).await.unwrap(), ["0050"]);
    db::accounts::close(
        &pool,
        etf,
        asset_tracker::domain::month::Month::parse("2026-05").unwrap(),
    )
    .await
    .unwrap();
    assert!(db::prices::tracked_symbols(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn form_offers_market_value_from_latest_close_in_month() {
    let pool = pool().await;
    let etf = setup(&pool).await;

    // 沒有收盤價：不顯示
    let (_, body) = get(&pool, "/snapshots/new?month=2026-04").await;
    assert!(!body.contains("填入市值"));
    assert!(!body.contains("hx-get=\"/snapshots/market-value\""));

    db::prices::upsert(
        &pool,
        &[
            quote("0050", "2026-03-31", 9_000),
            quote("0050", "2026-04-29", 9_650),
            quote("0050", "2026-04-30", 9_690),
            quote("0050", "2026-05-04", 9_999),
            quote("2330", "2026-04-30", 212_000),
        ],
    )
    .await
    .unwrap();
    // 同一天再寫一次：覆寫，不重複
    db::prices::upsert(&pool, &[quote("0050", "2026-04-30", 9_690)])
        .await
        .unwrap();

    let (_, body) = get(&pool, "/snapshots/new?month=2026-04").await;
    assert!(
        body.contains("填入股數後可依 2026-04-30 收盤 96.90 填入市值"),
        "{body}"
    );
    assert!(body.contains(&format!(r##"hx-target="#market-{etf}""##)));
    assert!(body.contains(r#""month": "2026-04""#));

    let (s, body) = get(
        &pool,
        &format!("/snapshots/market-value?account={etf}&month=2026-04&quantity-{etf}=1%2C000"),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains(&format!(
        r#"<button type="button" data-carry="96,900" data-target="amount-{etf}">填入市值 96,900</button>"#
    )), "{body}");
    assert!(body.contains("1,000 股 × 2026-04-30 收盤 96.90"));

    // 股數不合法：回到提示
    let (_, body) = get(
        &pool,
        &format!("/snapshots/market-value?account={etf}&month=2026-04&quantity-{etf}=abc"),
    )
    .await;
    assert!(body.contains("填入股數後可依"));
    // 該月沒有收盤價：空白
    let (_, body) = get(
        &pool,
        &format!("/snapshots/market-value?account={etf}&month=2026-06&quantity-{etf}=10"),
    )
    .await;
    assert!(body.trim().is_empty(), "{body}");
    assert_eq!(
        get(&pool, "/snapshots/market-value?account=999&month=2026-04")
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // 編輯表單或驗證失敗重新顯示時，依已填的股數直接顯示按鈕
    let (s, body, _) = post(
        &pool,
        "/snapshots",
        &[
            ("month", "2026-04"),
            (&format!("quantity-{etf}"), "2,000"),
            (&format!("cost-{etf}"), "180,000"),
            ("note", ""),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("填入市值 193,800"), "{body}");
}

async fn data_page(state: AppState) -> String {
    let res = app_with_state(state)
        .oneshot(Request::get("/data").body(Body::empty()).unwrap())
        .await
        .unwrap();
    String::from_utf8(
        to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

#[tokio::test]
async fn data_page_shows_fetch_status() {
    let pool = pool().await;
    let (_, body) = get(&pool, "/data").await;
    assert!(body.contains("已關閉（環境變數 <code>PRICE_FETCH=off</code>）"));

    let state = || AppState {
        pool: pool.clone(),
        backup_prefix: None,
        price_fetch: true,
        notify_host: None,
    };
    assert!(data_page(state()).await.contains("還沒有帳戶設定標的"));

    setup(&pool).await;
    db::prices::record_success(
        &pool,
        "twse",
        "2026-12-10T07:00:05+08:00",
        Some("2026-12-09"),
    )
    .await
    .unwrap();
    db::prices::record_failure(
        &pool,
        "tpex",
        "2026-12-10T07:00:06+08:00",
        "連線失敗：timeout",
    )
    .await
    .unwrap();
    let body = data_page(state()).await;
    assert!(body.contains(r#"追蹤的標的：<span class="symbol">0050</span>"#));
    assert!(body.contains("<td>2026-12-09</td>"));
    assert!(body.contains("<td>2026-12-10 07:00</td>"));
    assert!(body.contains("2026-12-10 07:00 失敗：連線失敗：timeout"));

    // 之後成功：清掉錯誤，最新日期保留
    db::prices::record_success(
        &pool,
        "tpex",
        "2026-12-10T08:00:00+08:00",
        Some("2026-12-10"),
    )
    .await
    .unwrap();
    let body = data_page(state()).await;
    assert!(!body.contains("失敗"));
}
