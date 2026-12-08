mod common;

use std::collections::HashMap;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{create, get, pool, post, send};
use sqlx::SqlitePool;

/// 送出快照表單；`amounts` 為 (帳戶 id, 原始輸入)。
async fn submit(
    pool: &SqlitePool,
    uri: &str,
    month: Option<&str>,
    amounts: &[(i64, &str)],
    note: &str,
) -> (StatusCode, String) {
    let mut owned: Vec<(String, String)> = amounts
        .iter()
        .map(|(id, v)| (format!("amount-{id}"), v.to_string()))
        .collect();
    if let Some(m) = month {
        owned.push(("month".into(), m.into()));
    }
    owned.push(("note".into(), note.into()));
    let fields: Vec<(&str, &str)> = owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let (s, b, _) = post(pool, uri, &fields).await;
    (s, b)
}

async fn entries(pool: &SqlitePool, date: &str) -> HashMap<i64, i64> {
    sqlx::query_as::<_, (i64, i64)>(
        "SELECT e.account_id, e.amount FROM snapshot_entries e
         JOIN snapshots s ON s.id = e.snapshot_id WHERE s.date = ?",
    )
    .bind(date)
    .fetch_all(pool)
    .await
    .unwrap()
    .into_iter()
    .collect()
}

/// 2026-03 原 Excel 的部分帳戶。
struct Accounts {
    ctbc: i64,
    fubon: i64,
    tsmc: i64,
    loan: i64,
}

async fn setup(pool: &SqlitePool) -> Accounts {
    Accounts {
        ctbc: create(pool, "甲銀行活存", "deposit", "2026-03").await,
        fubon: create(pool, "短債基金A", "investment", "2026-03").await,
        tsmc: create(pool, "個股A", "investment", "2026-03").await,
        loan: create(pool, "信用貸款", "long-term-debt", "2026-03").await,
    }
}

#[tokio::test]
async fn new_form_lists_surviving_accounts() {
    let pool = pool().await;
    setup(&pool).await;

    let (s, body) = get(&pool, "/snapshots/new?month=2026-03").await;
    assert_eq!(s, StatusCode::OK);
    for name in ["甲銀行活存", "短債基金A", "個股A", "信用貸款"] {
        assert!(body.contains(name), "{name}");
    }
    assert!(body.contains("無上月快照"));
    assert!(!body.contains("data-carry"));
    // 存款在投資之前、投資在長期債務之前
    let pos = |s: &str| body.find(s).unwrap();
    assert!(pos("甲銀行活存") < pos("個股A") && pos("個股A") < pos("信用貸款"));

    // 開立月份之前沒有存續帳戶
    let (_, body) = get(&pool, "/snapshots/new?month=2026-02").await;
    assert!(body.contains("2026-02 沒有存續的帳戶"));
}

#[tokio::test]
async fn create_requires_every_amount_and_keeps_input() {
    let pool = pool().await;
    let a = setup(&pool).await;

    let (s, body) = submit(
        &pool,
        "/snapshots",
        Some("2026-03"),
        &[
            (a.ctbc, "123,456"),
            (a.fubon, ""),
            (a.tsmc, "1.5"),
            (a.loan, "201500"),
        ],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("請填寫金額（可填 0）"));
    assert!(body.contains("請輸入整數金額"));
    assert!(body.contains("value=\"123,456\""), "保留使用者輸入");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM snapshots")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );

    let (s, body) = submit(
        &pool,
        "/snapshots",
        Some("2026-03"),
        &[
            (a.ctbc, "123,456"),
            (a.fubon, "５０，８１２"),
            (a.tsmc, "152300"),
            (a.loan, "0"),
        ],
        "月底",
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    assert_eq!(
        entries(&pool, "2026-03-31").await,
        HashMap::from([
            (a.ctbc, 123_456),
            (a.fubon, 50_812),
            (a.tsmc, 152_300),
            (a.loan, 0)
        ])
    );

    let (_, body) = get(&pool, "/snapshots/2026-03").await;
    assert!(body.contains("備註：月底"));
}

#[tokio::test]
async fn reference_closed_accounts_and_skipped_months() {
    let pool = pool().await;
    let a = setup(&pool).await;
    let all = [
        (a.ctbc, "123456"),
        (a.fubon, "50812"),
        (a.tsmc, "152300"),
        (a.loan, "201500"),
    ];
    assert_eq!(
        submit(&pool, "/snapshots", Some("2026-03"), &all, "")
            .await
            .0,
        StatusCode::SEE_OTHER
    );

    let (_, body) = get(&pool, "/snapshots/new?month=2026-04").await;
    assert!(body.contains("參考：2026-03"));
    assert!(body.contains("data-carry=\"123,456\""));

    // 短債基金A 自 2026-05 封存
    let (s, _, _) = post(
        &pool,
        &format!("/accounts/{}/close", a.fubon),
        &[("closed", "2026-05")],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, body) = get(&pool, "/snapshots/new?month=2026-04").await;
    assert!(body.contains("短債基金A"));
    let (_, body) = get(&pool, "/snapshots/new?month=2026-06").await;
    assert!(!body.contains("短債基金A"));
    // 跳過 4、5 月：參考仍是 2026-03
    assert!(body.contains("參考：2026-03"));

    // 送出已封存帳戶的金額：不屬於此快照
    let (s, body) = submit(
        &pool,
        "/snapshots",
        Some("2026-06"),
        &[(a.ctbc, "1"), (a.tsmc, "1"), (a.loan, "1"), (a.fubon, "1")],
        "",
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("不屬於此快照"));
}

#[tokio::test]
async fn blocked_months() {
    let pool = pool().await;
    let a = setup(&pool).await;
    let all = [(a.ctbc, "1"), (a.fubon, "1"), (a.tsmc, "1"), (a.loan, "1")];
    submit(&pool, "/snapshots", Some("2026-03"), &all, "").await;

    // 已有快照
    let (_, body) = get(&pool, "/snapshots/new?month=2026-03").await;
    assert!(body.contains("2026-03 已有快照"));
    assert!(body.contains("href=\"/snapshots/2026-03/edit\""));
    let (s, _) = submit(&pool, "/snapshots", Some("2026-03"), &all, "").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // 未來月份
    let (_, body) = get(&pool, "/snapshots/new?month=2999-01").await;
    assert!(body.contains("不能建立未來月份的快照"));
    let (s, _) = submit(&pool, "/snapshots", Some("2999-01"), &all, "").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn htmx_month_change_returns_partial() {
    let pool = pool().await;
    setup(&pool).await;
    let req = Request::get("/snapshots/new?month=2026-04")
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let (s, body, _) = send(&pool, req).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.starts_with("<div id=\"snapshot-fields\">"), "{body}");
    assert!(!body.contains("<html"));
}

#[tokio::test]
async fn edit_allows_blank_and_marks_unfilled() {
    let pool = pool().await;
    let a = setup(&pool).await;
    let all = [
        (a.ctbc, "123456"),
        (a.fubon, "50812"),
        (a.tsmc, "152300"),
        (a.loan, "201500"),
    ];
    submit(&pool, "/snapshots", Some("2026-03"), &all, "").await;

    // 事後新增一個開立月份較早的帳戶 → 2026-03 出現「未填」
    let hoya = create(&pool, "丙銀行活存", "deposit", "2026-03").await;
    let (s, body) = get(&pool, "/snapshots/2026-03/edit").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("丙銀行活存"));
    assert_eq!(body.matches("class=\"badge\">未填").count(), 1);
    assert!(body.contains("value=\"123,456\""), "既有金額以千分位顯示");

    // 未填留空可儲存；清空個股A = 刪除該筆金額
    let (s, body) = submit(
        &pool,
        "/snapshots/2026-03",
        None,
        &[
            (a.ctbc, "123,456"),
            (a.fubon, "50812"),
            (a.tsmc, ""),
            (a.loan, "201500"),
            (hoya, ""),
        ],
        "修正",
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    assert_eq!(
        entries(&pool, "2026-03-31").await,
        HashMap::from([(a.ctbc, 123_456), (a.fubon, 50_812), (a.loan, 201_500)])
    );
    let note: Option<String> = sqlx::query_scalar("SELECT note FROM snapshots")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(note.as_deref(), Some("修正"));

    // 不合法金額 → 422，原資料不變
    let (s, _) = submit(&pool, "/snapshots/2026-03", None, &[(a.ctbc, "abc")], "").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(entries(&pool, "2026-03-31").await.len(), 3);

    assert_eq!(
        get(&pool, "/snapshots/2026-04/edit").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&pool, "/snapshots/garbage/edit").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn delete_snapshot_cascades() {
    let pool = pool().await;
    let a = setup(&pool).await;
    let all = [(a.ctbc, "1"), (a.fubon, "1"), (a.tsmc, "1"), (a.loan, "1")];
    submit(&pool, "/snapshots", Some("2026-03"), &all, "").await;

    let (s, _, _) = post(&pool, "/snapshots/2026-03/delete", &[]).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM snapshot_entries")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let (_, body) = get(&pool, "/").await;
    assert!(body.contains("尚無快照"));

    // 刪除後帳戶已無金額，可以刪除
    let (s, _, _) = post(&pool, &format!("/accounts/{}/delete", a.tsmc), &[]).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
}
