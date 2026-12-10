mod common;

use axum::http::StatusCode;
use common::{create, get, import_excel, pool, post};

/// 擷取某月那一列（`data-month="…"` 起到 `</tr>`）。
fn row<'a>(body: &'a str, month: &str) -> &'a str {
    let start = body
        .find(&format!(r#"data-month="{month}""#))
        .unwrap_or_else(|| panic!("{month}"));
    let rest = &body[start..];
    &rest[..rest.find("</tr>").unwrap()]
}

#[tokio::test]
async fn shows_monthly_amounts_and_changes() {
    let pool = pool().await;
    let (ids, _) = import_excel(&pool).await;
    let id = ids["甲銀行活存"];

    let (s, body) = get(&pool, &format!("/accounts/{id}")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("<h1>甲銀行活存</h1>"));
    assert!(body.contains("資產・存款"));
    assert!(body.contains(r#"data-chart="line""#));
    assert!(body.contains(r#"href="/accounts" aria-current="page""#));

    let first = row(&body, "2026-03");
    assert!(first.contains(r#"data-value="123456""#), "{first}");
    assert!(first.contains("<td class=\"num change\">—</td>"), "{first}");
    let last = row(&body, "2026-07");
    assert!(last.contains(r#"data-value="94210""#), "{last}");
    assert!(last.contains("-3,913"), "{last}");
    assert!(body.find("2026-03").unwrap() < body.find("2026-07").unwrap());
}

#[tokio::test]
async fn closed_account_spans_its_lifetime() {
    let pool = pool().await;
    let (ids, _) = import_excel(&pool).await;
    let (_, body) = get(&pool, &format!("/accounts/{}", ids["短債基金A"])).await;
    assert!(body.contains("封存月份"));
    assert!(row(&body, "2026-04").contains("+224"));
    assert!(!body.contains(r#"data-month="2026-05""#));
}

#[tokio::test]
async fn gaps_are_not_zero() {
    let pool = pool().await;
    let (ids, _) = import_excel(&pool).await;
    post(&pool, "/snapshots/2026-05/delete", &[]).await;
    let (_, body) = get(&pool, &format!("/accounts/{}", ids["甲銀行活存"])).await;
    let r = row(&body, "2026-05");
    assert!(r.contains("沒有快照"), "{r}");
    assert!(!r.contains(r#"data-value=""#), "{r}");
    // 與上月快照（2026-04）相比：98,123 − 168,900
    assert!(row(&body, "2026-06").contains("-70,777"));

    // 開立月份在最後一張快照、尚未填金額
    let id = create(&pool, "戊證券交割戶", "deposit", "2026-07").await;
    let (_, body) = get(&pool, &format!("/accounts/{id}")).await;
    assert!(row(&body, "2026-07").contains("<span class=\"badge\">未填</span>"));
    assert!(body.contains("至少要有兩個月份有金額"));
    assert!(!body.contains("<canvas"));
}

#[tokio::test]
async fn account_without_snapshots() {
    let pool = pool().await;
    let id = create(&pool, "活存", "deposit", "2026-03").await;
    let (s, body) = get(&pool, &format!("/accounts/{id}")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("在任何快照中都沒有金額"));
    assert_eq!(get(&pool, "/accounts/999").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn names_link_to_history() {
    let pool = pool().await;
    let (ids, _) = import_excel(&pool).await;
    let link = format!(r#"<a href="/accounts/{}">短債基金A</a>"#, ids["短債基金A"]);
    let (_, body) = get(&pool, "/accounts").await;
    assert!(body.contains(&link), "已封存清單");
    let (_, body) = get(&pool, "/snapshots/2026-04").await;
    assert!(body.contains(&link), "快照檢視頁");
}
