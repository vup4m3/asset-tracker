//! 投資明細：標的、持股、實際投入與市值變動（docs/adr/0002）。
mod common;

use axum::http::StatusCode;
use common::{create, get, pool, post};
use sqlx::SqlitePool;

async fn create_with_symbol(
    pool: &SqlitePool,
    name: &str,
    category: &str,
    symbol: &str,
) -> (StatusCode, String) {
    let (s, body, _) = post(
        pool,
        "/accounts",
        &[
            ("name", name),
            ("category", category),
            ("institution", ""),
            ("opened", "2026-03"),
            ("symbol", symbol),
        ],
    )
    .await;
    (s, body)
}

async fn id_of(pool: &SqlitePool, name: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM accounts WHERE name = ?")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// 活存 + 台股ETF（0050），回傳 (活存 id, 台股ETF id)。
async fn setup(pool: &SqlitePool) -> (i64, i64) {
    let cash = create(pool, "活存", "deposit", "2026-03").await;
    let (s, body) = create_with_symbol(pool, "台股ETF", "investment", " 0050 ").await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{body}");
    (cash, id_of(pool, "台股ETF").await)
}

async fn save(
    pool: &SqlitePool,
    month: &str,
    cash: i64,
    etf: i64,
    (amount, quantity, cost): (&str, &str, &str),
) -> (StatusCode, String) {
    let (s, body, _) = post(
        pool,
        "/snapshots",
        &[
            ("month", month),
            (&format!("amount-{cash}"), "1,000"),
            (&format!("amount-{etf}"), amount),
            (&format!("quantity-{etf}"), quantity),
            (&format!("cost-{etf}"), cost),
            ("note", ""),
        ],
    )
    .await;
    (s, body)
}

async fn holding(pool: &SqlitePool, month: &str, account: i64) -> Option<(i64, i64)> {
    sqlx::query_as(
        "SELECT h.quantity, h.cost FROM snapshot_holdings h JOIN snapshots s ON s.id = h.snapshot_id
         WHERE substr(s.date, 1, 7) = ? AND h.account_id = ?",
    )
    .bind(month)
    .bind(account)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn symbol_is_validated_and_shown() {
    let pool = pool().await;
    let (_, etf) = setup(&pool).await;
    let (_, body) = get(&pool, "/accounts").await;
    assert!(
        body.contains(r#"<span class="symbol">0050</span>"#),
        "代號正規化後顯示"
    );

    let (s, body) = create_with_symbol(&pool, "定存", "deposit", "0050").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("「存款」分類不能設定標的"));
    assert!(body.contains(r#"value="0050""#), "保留輸入");
    let (s, body) = create_with_symbol(&pool, "個股", "investment", "台積電").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("請輸入台灣上市櫃代號"));

    // 有標的：不能改分類
    let edit = |category: &'static str, symbol: &'static str| {
        let pool = pool.clone();
        async move {
            post(
                &pool,
                &format!("/accounts/{etf}"),
                &[
                    ("name", "台股ETF"),
                    ("category", category),
                    ("institution", ""),
                    ("opened", "2026-03"),
                    ("symbol", symbol),
                ],
            )
            .await
        }
    };
    let (s, body, _) = edit("deposit", "0050").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("有標的的帳戶不能變更分類"));
    // 沒有持股紀錄：可以清除
    let (s, _, _) = edit("investment", "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (s, _, _) = edit("investment", "0050").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn new_snapshot_requires_holdings_for_symbol_accounts() {
    let pool = pool().await;
    let (cash, etf) = setup(&pool).await;

    let (_, body) = get(&pool, "/snapshots/new?month=2026-03").await;
    assert!(body.contains(&format!(r#"name="quantity-{etf}""#)));
    assert!(body.contains(&format!(r#"name="cost-{etf}""#)));
    assert!(
        !body.contains(&format!(r#"name="quantity-{cash}""#)),
        "沒有標的不顯示持股"
    );

    let (s, body) = save(&pool, "2026-03", cash, etf, ("96,900", "", "")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("請填寫股數（可填 0）"));
    assert!(body.contains("請填寫投入成本（可填 0）"));
    assert!(body.contains(r#"value="96,900""#));

    let (s, _) = save(&pool, "2026-03", cash, etf, ("96,900", "1,000", "90,000")).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(holding(&pool, "2026-03", etf).await, Some((1_000, 90_000)));
    assert_eq!(holding(&pool, "2026-03", cash).await, None);

    // 下個月：「沿用上月」連同股數與投入成本
    let (_, body) = get(&pool, "/snapshots/new?month=2026-04").await;
    assert!(body.contains(&format!(
        r#"data-carry-quantity="1,000" data-quantity-target="quantity-{etf}""#
    )));
    assert!(body.contains(&format!(
        r#"data-carry-cost="90,000" data-cost-target="cost-{etf}""#
    )));
}

#[tokio::test]
async fn holdings_go_with_amounts() {
    let pool = pool().await;
    let (cash, etf) = setup(&pool).await;
    save(&pool, "2026-03", cash, etf, ("96,900", "1,000", "90,000")).await;
    let update = |amount: &'static str, quantity: &'static str, cost: &'static str| {
        let pool = pool.clone();
        async move {
            post(
                &pool,
                "/snapshots/2026-03",
                &[
                    (&format!("amount-{cash}") as &str, "1,000"),
                    (&format!("amount-{etf}"), amount),
                    (&format!("quantity-{etf}"), quantity),
                    (&format!("cost-{etf}"), cost),
                    ("note", ""),
                ],
            )
            .await
        }
    };

    // 編輯時持股可以留空（未填）
    let (s, _, _) = update("96,900", "", "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(holding(&pool, "2026-03", etf).await, None);
    let (_, body) = get(&pool, &format!("/accounts/{etf}")).await;
    assert!(body.contains("持股未填"));

    // 有持股就要有金額
    let (s, body, _) = update("", "1,000", "90,000").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("有持股時必須填金額"));

    // 已有持股紀錄：不能清除標的
    update("96,900", "1,000", "90,000").await;
    let (s, body, _) = post(
        &pool,
        &format!("/accounts/{etf}"),
        &[
            ("name", "台股ETF"),
            ("category", "investment"),
            ("institution", ""),
            ("opened", "2026-03"),
            ("symbol", ""),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("已有持股紀錄，不能清除標的"));

    // 清空金額：持股一併刪除，帳戶回到未填
    let (s, _, _) = update("", "", "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(holding(&pool, "2026-03", etf).await, None);
}

#[tokio::test]
async fn shows_invested_and_market_change() {
    let pool = pool().await;
    let (cash, etf) = setup(&pool).await;
    save(&pool, "2026-03", cash, etf, ("95,000", "1,000", "90,000")).await;
    // 加碼 500 股（投入 50,000），市值 150,000
    save(&pool, "2026-04", cash, etf, ("150,000", "1,500", "140,000")).await;

    let (_, body) = get(&pool, "/snapshots/2026-04").await;
    assert!(
        body.contains(r#"有標的的帳戶較 2026-03：實際投入 <span class="num">+50,000</span>、市值變動 <span class="num">+5,000</span>"#),
        "{body}"
    );
    assert!(!body.contains("未計入"));
    // 存款區塊沒有標的：不顯示
    assert_eq!(body.matches("有標的的帳戶較").count(), 1);

    let (_, body) = get(&pool, &format!("/accounts/{etf}")).await;
    assert!(body.contains("<dt>標的</dt><dd>0050</dd>"));
    let start = body.find(r#"data-month="2026-04""#).unwrap();
    let row = &body[start..start + body[start..].find("</tr>").unwrap()];
    for text in ["1,500", "140,000", "93.33", "+10,000", "+50,000", "+5,000"] {
        assert!(row.contains(text), "{text}: {row}");
    }
}

#[tokio::test]
async fn flow_notes_accounts_missing_holdings() {
    let pool = pool().await;
    let (cash, etf) = setup(&pool).await;
    save(&pool, "2026-03", cash, etf, ("95,000", "1,000", "90,000")).await;
    save(&pool, "2026-04", cash, etf, ("96,000", "1,000", "90,000")).await;
    let (s, _) = create_with_symbol(&pool, "個股A", "investment", "2330").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, body) = get(&pool, "/snapshots/2026-04").await;
    assert!(body.contains("實際投入 <span class=\"num\">0</span>、市值變動 <span class=\"num\">+1,000</span>（1 個帳戶缺金額或持股，未計入）"), "{body}");
}

#[tokio::test]
async fn backup_round_trips_symbols_and_holdings() {
    let pool = pool().await;
    let (cash, etf) = setup(&pool).await;
    save(&pool, "2026-03", cash, etf, ("95,000", "1,000", "90,000")).await;
    let (_, json) = get(&pool, "/data/export.json").await;
    assert!(json.contains(r#""symbol": "0050""#), "{json}");
    assert!(json.contains(r#""quantity": 1000"#));

    let restored = common::pool().await;
    let (s, _, _) = post(
        &restored,
        "/data/import/confirm",
        &[("backup", &json), ("confirm", "on")],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let etf = id_of(&restored, "台股ETF").await;
    assert_eq!(
        holding(&restored, "2026-03", etf).await,
        Some((1_000, 90_000))
    );
}

#[tokio::test]
async fn crypto_accounts_hold_btc_in_sats() {
    let pool = pool().await;
    let (s, body) = create_with_symbol(&pool, "冷錢包", "crypto", "eth").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("加密資產目前只支援 BTC"));
    let (s, _) = create_with_symbol(&pool, "冷錢包", "crypto", " btc ").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let wallet = id_of(&pool, "冷錢包").await;

    let (_, body) = get(&pool, "/snapshots/new?month=2026-03").await;
    assert!(body.contains(&format!(
        r#"<label for="quantity-{wallet}">數量（sats）</label>"#
    )));
    let (s, body, _) = post(
        &pool,
        "/snapshots",
        &[
            ("month", "2026-03"),
            (&format!("amount-{wallet}"), "15,000"),
            ("note", ""),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("請填寫數量（可填 0）"));

    let (s, _, _) = post(
        &pool,
        "/snapshots",
        &[
            ("month", "2026-03"),
            (&format!("amount-{wallet}"), "15,000"),
            (&format!("quantity-{wallet}"), "1,000,000"),
            (&format!("cost-{wallet}"), "14,000"),
            ("note", ""),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let (_, body) = get(&pool, &format!("/accounts/{wallet}")).await;
    assert!(body.contains(r#"<th class="num">數量（sats）</th>"#));
    assert!(body.contains(r#"<th class="num">平均成本（每 BTC）</th>"#));
    // 0.01 BTC 投入 14,000 → 每 BTC 1,400,000；未實現損益 +1,000
    assert!(
        body.contains("1,400,000") && body.contains("+1,000"),
        "{body}"
    );

    // 價格：每 BTC 元
    asset_tracker::db::prices::upsert(
        &pool,
        &[asset_tracker::db::prices::Quote {
            symbol: "BTC".into(),
            date: "2026-03-31".into(),
            price: 1_575_000,
        }],
    )
    .await
    .unwrap();
    let (_, body) = get(
        &pool,
        &format!("/snapshots/market-value?account={wallet}&month=2026-03&quantity-{wallet}=1%2C230%2C000"),
    )
    .await;
    assert!(body.contains("填入市值 19,373"), "{body}");
    assert!(body.contains("1,230,000 sats × 2026-03-31 價格 1,575,000"));
}
