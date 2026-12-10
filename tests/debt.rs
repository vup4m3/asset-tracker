//! 債務細節：年利率、每月應繳、繳款日、預估還清日與首頁繳款提醒。
mod common;

use asset_tracker::domain::debt;
use asset_tracker::domain::month::{Month, TAIPEI_UTC_OFFSET_SECS};
use asset_tracker::domain::time::LocalDateTime;
use axum::http::StatusCode;
use common::{create, get, pool, post};
use sqlx::SqlitePool;

async fn create_debt(
    pool: &SqlitePool,
    name: &str,
    terms: [(&str, &str); 3],
) -> (StatusCode, String) {
    let mut fields = vec![
        ("name", name),
        ("category", "long-term-debt"),
        ("institution", ""),
        ("opened", "2026-03"),
        ("symbol", ""),
    ];
    fields.extend(terms);
    let (s, body, _) = post(pool, "/accounts", &fields).await;
    (s, body)
}

async fn id_of(pool: &SqlitePool, name: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM accounts WHERE name = ?")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn set_amount(pool: &SqlitePool, date: &str, account: i64, amount: i64) {
    let sid: i64 = sqlx::query_scalar("INSERT INTO snapshots (date) VALUES (?) RETURNING id")
        .bind(date)
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO snapshot_entries (snapshot_id, account_id, amount) VALUES (?, ?, ?)")
        .bind(sid)
        .bind(account)
        .bind(amount)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn debt_terms_are_validated_and_shown() {
    let pool = pool().await;
    let (s, body) = create_debt(
        &pool,
        "信用貸款",
        [("rate", "abc"), ("payment", "-1"), ("due_day", "32")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("請輸入年利率（%）"));
    assert!(body.contains("每月應繳必須大於 0"));
    assert!(body.contains("繳款日請輸入 1～31"));
    assert!(body.contains(r#"name="rate" value="abc""#), "保留輸入");

    let (s, body) = create_debt(
        &pool,
        "信用貸款",
        [("rate", "12"), ("payment", "10,000"), ("due_day", "31")],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    let loan = id_of(&pool, "信用貸款").await;

    let (_, body) = get(&pool, &format!("/accounts/{loan}/edit")).await;
    assert!(body.contains(r#"name="rate" value="12""#));
    assert!(body.contains(r#"name="payment" value="10,000""#));
    assert!(body.contains(r#"name="due_day" value="31""#));

    // 還沒有金額
    let (_, body) = get(&pool, &format!("/accounts/{loan}")).await;
    assert!(body.contains("<dd>12%</dd>"));
    assert!(body.contains("每月 31 日（該月沒有這一天則為月底）"));
    assert!(body.contains("還沒有任何快照金額，無法估算"));

    // 以最新一張快照的金額估算：100,000、12%、每月 10,000 → 11 個月
    set_amount(&pool, "2026-03-31", loan, 120_000).await;
    set_amount(&pool, "2026-04-30", loan, 100_000).await;
    let (_, body) = get(&pool, &format!("/accounts/{loan}")).await;
    assert!(
        body.contains("2027-03（約 11 個月）（依 2026-04 的金額 100,000 逐月模擬）"),
        "{body}"
    );

    // 付不出利息
    let (s, _, _) = post(
        &pool,
        &format!("/accounts/{loan}"),
        &[
            ("name", "信用貸款"),
            ("category", "long-term-debt"),
            ("institution", ""),
            ("opened", "2026-03"),
            ("symbol", ""),
            ("rate", "12"),
            ("payment", "1,000"),
            ("due_day", ""),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, body) = get(&pool, &format!("/accounts/{loan}")).await;
    assert!(body.contains("以目前月付無法還清"));
    assert!(!body.contains("繳款日</dt>"));
}

#[tokio::test]
async fn asset_accounts_ignore_debt_terms() {
    let pool = pool().await;
    let (s, _, _) = post(
        &pool,
        "/accounts",
        &[
            ("name", "活存"),
            ("category", "deposit"),
            ("institution", ""),
            ("opened", "2026-03"),
            ("symbol", ""),
            ("rate", "1"),
            ("payment", "100"),
            ("due_day", "5"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let id = id_of(&pool, "活存").await;
    let stored: (Option<i64>, Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT interest_rate, monthly_payment, due_day FROM accounts WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, (None, None, None));
    let (_, body) = get(&pool, &format!("/accounts/{id}")).await;
    assert!(!body.contains("還款"));
}

#[tokio::test]
async fn home_reminds_due_dates_within_three_days() {
    let pool = pool().await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let today = LocalDateTime::from_unix_secs(now, TAIPEI_UTC_OFFSET_SECS);
    let month = Month::new(today.year, today.month).unwrap();
    let in_days = |n: u32| {
        // 今天之後第 n 天的「日」（跨月時取下個月）
        let d = today.day + n;
        if d <= month.days_in_month() {
            d
        } else {
            d - month.days_in_month()
        }
    };

    create(&pool, "活存", "deposit", "2026-01").await;
    let day = |n: u32| in_days(n).to_string();
    let (today_day, far_day) = (day(0), day(10));
    create_debt(
        &pool,
        "信用卡",
        [("rate", ""), ("payment", ""), ("due_day", &today_day)],
    )
    .await;
    create_debt(
        &pool,
        "車貸",
        [("rate", ""), ("payment", ""), ("due_day", &far_day)],
    )
    .await;
    let card = id_of(&pool, "信用卡").await;

    let (_, body) = get(&pool, "/").await;
    let expected = debt::upcoming_due((month, today.day), in_days(0)).unwrap();
    assert!(
        body.contains(&format!(
            r#"繳款提醒：<a href="/accounts/{card}">信用卡</a> 的繳款日是 {}（今天）"#,
            expected.0
        )),
        "{body}"
    );
    assert!(!body.contains("車貸</a> 的繳款日"));

    // 封存後不提醒
    common::snapshot(&pool, "2026-01-31", &[]).await;
    asset_tracker::db::accounts::close(&pool, card, month.next())
        .await
        .unwrap();
    let (_, body) = get(&pool, "/").await;
    assert!(!body.contains("繳款提醒"));
}

#[tokio::test]
async fn backup_round_trips_debt_terms() {
    let source = pool().await;
    create_debt(
        &source,
        "信用貸款",
        [("rate", "2.345"), ("payment", "12,000"), ("due_day", "15")],
    )
    .await;
    let (_, json) = get(&source, "/data/export.json").await;
    assert!(json.contains(r#""interest_rate": "2.345""#), "{json}");
    assert!(json.contains(r#""monthly_payment": 12000"#));
    assert!(json.contains(r#""due_day": 15"#));

    let target = pool().await;
    let (s, _, _) = post(
        &target,
        "/data/import/confirm",
        &[("backup", &json), ("confirm", "on")],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, again) = get(&target, "/data/export.json").await;
    let strip = |s: &str| {
        s.lines()
            .filter(|l| !l.contains("exported_at"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(strip(&again), strip(&json));

    // 不合法的值與資產帳戶上的還款條件：整批拒絕
    let bad = json.replace(r#""due_day": 15"#, r#""due_day": 40"#);
    let (s, body, _) = post(
        &target,
        "/data/import/confirm",
        &[("backup", &bad), ("confirm", "on")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("繳款日請輸入 1～31"), "{body}");
    let bad = json.replace("長期債務", "存款");
    let (s, body, _) = post(
        &target,
        "/data/import/confirm",
        &[("backup", &bad), ("confirm", "on")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("不是債務帳戶"), "{body}");
}
