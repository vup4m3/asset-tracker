mod common;

use axum::http::StatusCode;
use common::{get, import_excel, pool, post};

/// 擷取某月那一列（`data-month="…"` 起到 `</tr>`）。
fn row<'a>(body: &'a str, month: &str) -> &'a str {
    let start = body
        .find(&format!(r#"data-month="{month}""#))
        .unwrap_or_else(|| panic!("{month}"));
    let rest = &body[start..];
    &rest[..rest.find("</tr>").unwrap()]
}

#[tokio::test]
async fn shows_monthly_totals_matching_acceptance_table() {
    let pool = pool().await;
    import_excel(&pool).await;
    let (s, body) = get(&pool, "/trends").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains(r#"data-chart="line""#));
    assert!(body.contains(r#"href="/trends" aria-current="page""#));

    for (month, net_worth, assets, liabilities, ratio) in [
        ("2026-03", 318_716, 542_086, 223_370, "41.2%"),
        ("2026-07", 331_995, 567_135, 235_140, "41.5%"),
    ] {
        let r = row(&body, month);
        for v in [net_worth, assets, liabilities] {
            assert!(
                r.contains(&format!(r#"data-value="{v}""#)),
                "{month} {v}: {r}"
            );
        }
        assert!(r.contains(ratio), "{month}");
    }
    // 月份由舊到新
    assert!(body.find("2026-03").unwrap() < body.find("2026-07").unwrap());
}

#[tokio::test]
async fn skipped_month_is_listed_without_values() {
    let pool = pool().await;
    import_excel(&pool).await;
    let (s, _, _) = post(&pool, "/snapshots/2026-05/delete", &[]).await;
    assert_eq!(s, StatusCode::SEE_OTHER);

    let (_, body) = get(&pool, "/trends").await;
    let r = row(&body, "2026-05");
    assert!(r.contains("沒有快照"), "{r}");
    assert!(!r.contains(r#"data-value=""#), "{r}");
    assert!(row(&body, "2026-06").contains(r#"data-value="341226""#));
}

#[tokio::test]
async fn needs_two_snapshots_for_a_line() {
    let pool = pool().await;
    let (_, body) = get(&pool, "/trends").await;
    assert!(body.contains("尚無快照"));
    assert!(!body.contains("<canvas"));

    import_excel(&pool).await;
    for m in ["2026-04", "2026-05", "2026-06", "2026-07"] {
        post(&pool, &format!("/snapshots/{m}/delete"), &[]).await;
    }
    let (_, body) = get(&pool, "/trends").await;
    assert!(body.contains("至少要有兩張快照"));
    assert!(!body.contains("<canvas"));
    assert!(row(&body, "2026-03").contains(r#"data-value="318716""#));
}
