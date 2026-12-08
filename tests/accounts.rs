mod common;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use common::{create, encode, get, pool, post, send, snapshot};
use sqlx::SqlitePool;

async fn account_row(pool: &SqlitePool, id: i64) -> (String, String, String, Option<String>, i64) {
    sqlx::query_as(
        "SELECT name, category, created_at, closed_at, sort_order FROM accounts WHERE id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn create_and_list() {
    let pool = pool().await;
    let (status, body, _) = post(
        &pool,
        "/accounts",
        &[
            ("name", "  甲銀行活存 "),
            ("category", "deposit"),
            ("institution", "甲銀行"),
            ("opened", "2026-03"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER, "{body}");

    let row: (String, String, String, Option<String>, String) =
        sqlx::query_as("SELECT name, kind, category, institution, created_at FROM accounts")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        row,
        (
            "甲銀行活存".into(),
            "asset".into(),
            "存款".into(),
            Some("甲銀行".into()),
            "2026-03-01".into()
        )
    );

    let (status, body) = get(&pool, "/accounts").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("甲銀行活存"));
    assert!(body.contains("id=\"group-deposit\""));

    let (status, body) = get(&pool, "/accounts/new").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<option value=\"甲銀行\">"), "機構輸入提示");
}

#[tokio::test]
async fn create_rejects_invalid_input_and_keeps_values() {
    let pool = pool().await;
    create(&pool, "信用貸款", "long-term-debt", "2026-03").await;

    let (status, body, _) = post(
        &pool,
        "/accounts",
        &[
            ("name", "信用貸款"),
            ("category", "deposit"),
            ("institution", "丙銀行"),
            ("opened", ""),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("已有同名帳戶"));
    assert!(body.contains("請選擇開立月份"));
    assert!(body.contains("value=\"丙銀行\""), "保留使用者輸入");

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn edit_rules() {
    let pool = pool().await;
    let a = create(&pool, "短債基金B", "investment", "2026-03").await;
    let b = create(&pool, "個股A", "investment", "2026-03").await;
    create(&pool, "甲銀行活存", "deposit", "2026-03").await;
    snapshot(&pool, "2026-04-30", &[a]).await;

    let edit = |name: &'static str, category: &'static str, opened: &'static str| {
        [
            ("name", name),
            ("category", category),
            ("institution", ""),
            ("opened", opened),
        ]
    };

    // 不可改成債務分類
    let (s, body, _) = post(
        &pool,
        &format!("/accounts/{a}"),
        &edit("短債基金B", "short-term-debt", "2026-03"),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    // 開立月份不可晚於最早一筆金額
    let (s, body, _) = post(
        &pool,
        &format!("/accounts/{a}"),
        &edit("短債基金B", "investment", "2026-05"),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("2026-04 的快照已有此帳戶的金額"));
    // 不可與其他帳戶同名
    let (s, _, _) = post(
        &pool,
        &format!("/accounts/{a}"),
        &edit("個股A", "investment", "2026-03"),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // 改名 + 改分類（同種類）：移到新分類最後
    let (s, body, _) = post(
        &pool,
        &format!("/accounts/{a}"),
        &edit("甲銀行債券", "deposit", "2026-01"),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let (name, category, created_at, _, sort_order) = account_row(&pool, a).await;
    assert_eq!(
        (name.as_str(), category.as_str(), created_at.as_str()),
        ("甲銀行債券", "存款", "2026-01-01")
    );
    assert_eq!(sort_order, 1);

    // 不改名時不算重名
    let (s, _, _) = post(
        &pool,
        &format!("/accounts/{b}"),
        &edit("個股A", "investment", "2026-03"),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);

    assert_eq!(
        get(&pool, "/accounts/999/edit").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn close_reopen_and_delete() {
    let pool = pool().await;
    let fubon = create(&pool, "短債基金A", "investment", "2026-03").await;
    snapshot(&pool, "2026-03-31", &[fubon]).await;
    snapshot(&pool, "2026-04-30", &[fubon]).await;

    // 封存月份必須晚於最後一筆金額（2026-04）
    let (s, body, _) = post(
        &pool,
        &format!("/accounts/{fubon}/close"),
        &[("closed", "2026-04")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("封存月份必須晚於 2026-04"));
    assert!(body.contains("value=\"2026-04\""), "保留使用者輸入");

    let (s, _, _) = post(
        &pool,
        &format!("/accounts/{fubon}/close"),
        &[("closed", "2026-05")],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, _, _, closed_at, _) = account_row(&pool, fubon).await;
    assert_eq!(closed_at.as_deref(), Some("2026-05-01"));

    let (_, body) = get(&pool, "/accounts").await;
    assert!(body.contains("已封存"));

    // 尚無 2026-05 之後的快照：可取消封存（撤銷誤封存）
    let (s, _, _) = post(&pool, &format!("/accounts/{fubon}/reopen"), &[]).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    post(
        &pool,
        &format!("/accounts/{fubon}/close"),
        &[("closed", "2026-05")],
    )
    .await;

    // 有了 2026-05 的快照後，不可取消封存
    snapshot(&pool, "2026-05-31", &[]).await;
    let (_, body) = get(&pool, &format!("/accounts/{fubon}/edit")).await;
    assert!(body.contains("無法取消封存"));
    let (s, _, _) = post(&pool, &format!("/accounts/{fubon}/reopen"), &[]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // 有金額的帳戶不可刪除
    let (s, _, _) = post(&pool, &format!("/accounts/{fubon}/delete"), &[]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // 沒有金額的帳戶可以刪除
    let typo = create(&pool, "打錯的帳戶", "deposit", "2026-03").await;
    let (s, _, _) = post(&pool, &format!("/accounts/{typo}/delete"), &[]).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

async fn order(pool: &SqlitePool, category: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT name FROM accounts WHERE category = ? AND status = 'active' ORDER BY sort_order, id")
        .bind(category)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn move_within_category() {
    let pool = pool().await;
    create(&pool, "台股ETF", "investment", "2026-03").await;
    create(&pool, "美股ETF", "investment", "2026-03").await;
    let tsmc = create(&pool, "個股A", "investment", "2026-03").await;
    create(&pool, "甲銀行活存", "deposit", "2026-03").await;

    let (s, body, _) = post(&pool, &format!("/accounts/{tsmc}/move?dir=up"), &[]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        body.starts_with("<section class=\"account-group\" id=\"group-investment\">"),
        "{body}"
    );
    assert_eq!(order(&pool, "投資").await, ["台股ETF", "個股A", "美股ETF"]);

    post(&pool, &format!("/accounts/{tsmc}/move?dir=up"), &[]).await;
    post(&pool, &format!("/accounts/{tsmc}/move?dir=up"), &[]).await; // 已在最前，不動
    assert_eq!(order(&pool, "投資").await, ["個股A", "台股ETF", "美股ETF"]);
    assert_eq!(order(&pool, "存款").await, ["甲銀行活存"]);

    let (s, _, _) = post(&pool, &format!("/accounts/{tsmc}/move?dir=sideways"), &[]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn csrf_rejects_cross_origin_posts() {
    let pool = pool().await;
    let form = encode(&[
        ("name", "x"),
        ("category", "deposit"),
        ("institution", ""),
        ("opened", "2026-03"),
    ]);
    let req = |origin: &str, extra: Option<(&str, &str)>| {
        let mut b = Request::post("/accounts")
            .header(header::HOST, "192.168.1.10:3000")
            .header(header::ORIGIN, origin)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        if let Some((k, v)) = extra {
            b = b.header(k, v);
        }
        b.body(Body::from(form.clone())).unwrap()
    };

    let (s, _, _) = send(&pool, req("http://evil.example", None)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = send(&pool, req("null", None)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = send(
        &pool,
        req(
            "http://192.168.1.10:3000",
            Some(("sec-fetch-site", "cross-site")),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, _, _) = send(
        &pool,
        req(
            "http://192.168.1.10:3000",
            Some(("sec-fetch-site", "same-origin")),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
}
