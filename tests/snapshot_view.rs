mod common;

use axum::http::{header, StatusCode};
use common::{create, get, import_excel, pool, post};

/// 擷取 `<dt>{label}</dt><dd ...>{value}</dd>` 的值。
fn total(body: &str, label: &str) -> String {
    let start = body
        .find(&format!("<dt>{label}</dt>"))
        .unwrap_or_else(|| panic!("{label}"));
    let rest = &body[start..];
    let open = rest.find("<dd").unwrap();
    let value_start = open + rest[open..].find('>').unwrap() + 1;
    let value_end = value_start + rest[value_start..].find("</dd>").unwrap();
    rest[value_start..value_end].to_string()
}

/// 擷取某列（帳戶名稱或「xx合計」）右側的金額。
fn row_amount(body: &str, label: &str) -> String {
    let start = body
        .find(&format!(">{label}</"))
        .unwrap_or_else(|| panic!("{label}"));
    let rest = &body[start..];
    let td = rest.find("<td class=\"num").unwrap();
    let value_start = td + rest[td..].find('>').unwrap() + 1;
    let value_end = value_start + rest[value_start..].find("</td>").unwrap();
    rest[value_start..value_end].trim().to_string()
}

#[tokio::test]
async fn view_matches_excel_layout_and_totals() {
    let pool = pool().await;
    import_excel(&pool).await;

    let (s, body) = get(&pool, "/snapshots/2026-07").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(total(&body, "資產合計"), "567,135");
    assert_eq!(total(&body, "債務合計"), "235,140");
    assert_eq!(total(&body, "淨資產"), "331,995");
    assert_eq!(total(&body, "負債比"), "41.5%");
    assert_eq!(row_amount(&body, "甲銀行活存"), "94,210");
    assert_eq!(row_amount(&body, "存款合計"), "126,425");
    assert_eq!(row_amount(&body, "投資合計"), "440,710");
    assert_eq!(row_amount(&body, "近期債務合計"), "41,380");
    assert_eq!(row_amount(&body, "長期債務合計"), "193,760");

    // 資產在債務之前（左、右），沒有帳戶的分類不顯示
    assert!(body.find("<h2>資產</h2>").unwrap() < body.find("<h2>債務</h2>").unwrap());
    assert!(!body.contains("加密資產"));
    // 7 月已無短債基金A
    assert!(!body.contains("短債基金A"));
    assert!(!body.contains("未填"));
}

#[tokio::test]
async fn closed_account_shown_in_its_months_and_navigation() {
    let pool = pool().await;
    import_excel(&pool).await;

    let (_, body) = get(&pool, "/snapshots/2026-04").await;
    assert_eq!(row_amount(&body, "短債基金A"), "51,036");
    assert!(!body.contains("已封存"));
    assert!(body.contains("href=\"/snapshots/2026-03\" rel=\"prev\""));
    assert!(body.contains("href=\"/snapshots/2026-05\" rel=\"next\""));

    let (_, body) = get(&pool, "/snapshots/2026-03").await;
    assert!(!body.contains("rel=\"prev\""));

    assert_eq!(
        get(&pool, "/snapshots/2026-08").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&pool, "/snapshots/garbage").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn home_shows_latest_and_month_list() {
    let pool = pool().await;
    import_excel(&pool).await;

    let (s, body) = get(&pool, "/").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("<h1>2026-07 快照</h1>"));
    assert!(body.contains("href=\"/snapshots/2026-07\" aria-current=\"page\""));
    for month in ["2026-03", "2026-04", "2026-05", "2026-06"] {
        assert!(
            body.contains(&format!("href=\"/snapshots/{month}\"")),
            "{month}"
        );
    }
    // 新的在前
    assert!(
        body.find("/snapshots/2026-07\"").unwrap() < body.find("/snapshots/2026-03\"").unwrap()
    );

    // 舊的清單頁轉到首頁
    let (s, _, res) = common::send(
        &pool,
        axum::http::Request::get("/snapshots")
            .body(axum::body::Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(res.headers()[header::LOCATION], "/");
}

#[tokio::test]
async fn unfilled_accounts_are_flagged() {
    let pool = pool().await;
    import_excel(&pool).await;
    create(&pool, "戊證券交割戶", "deposit", "2026-03").await;

    let (_, body) = get(&pool, "/snapshots/2026-03").await;
    assert!(body.contains("此快照有 1 個帳戶未填"));
    assert!(body.contains("戊證券交割戶"));
    assert_eq!(
        row_amount(&body, "戊證券交割戶"),
        "<span class=\"badge\">未填</span>"
    );
    // 合計不含未填帳戶
    assert_eq!(total(&body, "資產合計"), "542,086");
}

#[tokio::test]
async fn negative_amounts_and_non_positive_assets() {
    let pool = pool().await;
    let card = create(&pool, "信用卡", "short-term-debt", "2026-03").await;
    let cash = create(&pool, "活存", "deposit", "2026-03").await;
    let (s, _, res) = post(
        &pool,
        "/snapshots",
        &[
            ("month", "2026-03"),
            (&format!("amount-{card}"), "-500"),
            (&format!("amount-{cash}"), "0"),
            ("note", ""),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(
        res.headers()[header::LOCATION],
        "/snapshots/2026-03",
        "儲存後轉到檢視頁"
    );

    let (_, body) = get(&pool, "/snapshots/2026-03").await;
    assert!(body.contains("<td class=\"num negative\">-500</td>"));
    assert_eq!(total(&body, "淨資產"), "500");
    assert_eq!(total(&body, "負債比"), "—", "資產合計為 0");
}

#[tokio::test]
async fn empty_home_guides_next_steps() {
    let pool = pool().await;
    let (s, body) = get(&pool, "/").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("尚無快照"));
    assert!(body.contains("href=\"/accounts/new\""));
    assert!(body.contains("href=\"/snapshots/new\""));
}

#[tokio::test]
async fn shows_asset_allocation_with_table_view() {
    let pool = pool().await;
    import_excel(&pool).await;
    let (s, body) = get(&pool, "/snapshots/2026-07").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("<h2>資產配置</h2>"));
    assert!(body.contains(r#"data-chart="donut""#));
    assert!(body.contains("/static/chart.umd.min.js"));
    // 圖表資料在表格的 data-* 屬性；配色依分類固定（存款 = 1、投資 = 2）
    assert!(body.contains(r#"data-series="1" data-value="126425" data-label="存款""#));
    assert!(body.contains(r#"data-series="2" data-value="440710" data-label="投資""#));
    assert!(body.contains("22.3%") && body.contains("77.7%"));
    // 沒有加密資產：不出現
    assert!(!body.contains(r#"data-label="加密資產""#));
}

#[tokio::test]
async fn chart_scripts_are_served_locally() {
    let pool = pool().await;
    for path in ["/static/chart.umd.min.js", "/static/charts.js"] {
        let (s, body) = get(&pool, path).await;
        assert_eq!(s, StatusCode::OK, "{path}");
        assert!(!body.is_empty());
    }
}

#[tokio::test]
async fn shows_investment_positions_in_display_order() {
    let pool = pool().await;
    import_excel(&pool).await;
    let (_, body) = get(&pool, "/snapshots/2026-07").await;
    assert!(body.contains("<figcaption>投資部位</figcaption>"));
    let start = body
        .find(r#"id="positions-table""#)
        .expect("positions table");
    let table = &body[start..start + body[start..].find("</table>").unwrap()];
    // 依帳戶顯示順序、配色依序 1～4；已封存的短債基金A 不在 7 月
    let expected = [
        ("1", 168_450, "台股ETF", "38.2%"),
        ("2", 46_120, "美股ETF", "10.5%"),
        ("3", 61_340, "短債基金B", "13.9%"),
        ("4", 164_800, "個股A", "37.4%"),
    ];
    let mut pos = 0;
    for (series, value, label, share) in expected {
        let needle = format!(r#"data-series="{series}" data-value="{value}" data-label="{label}""#);
        let at = table[pos..]
            .find(&needle)
            .unwrap_or_else(|| panic!("{needle}"))
            + pos;
        assert!(table[at..].contains(share), "{label} {share}");
        pos = at;
    }
    assert!(!table.contains("短債基金A"));
}
