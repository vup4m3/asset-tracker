//! 驗收測試：匯入原 Excel（docs/2026.xlsx）的資料後，彙總必須與 Excel 完全吻合。
//! 期望值抄自 CLAUDE.md「驗收測試資料」，與 fixture 各自獨立。

mod common;

use asset_tracker::db;
use asset_tracker::domain::account::Category;
use asset_tracker::domain::month::Month;
use asset_tracker::domain::snapshot::SnapshotDraft;
use common::acceptance::{assert_matches, summary, EXPECTED};
use common::{import_excel as import, pool};

fn m(s: &str) -> Month {
    Month::parse(s).unwrap()
}

#[tokio::test]
async fn summaries_match_excel() {
    let pool = pool().await;
    let (_, snapshots) = import(&pool).await;
    assert_eq!(snapshots.len(), EXPECTED.len());
    for e in &EXPECTED {
        assert_matches(&summary(&pool, snapshots[&m(e.month)]).await, e);
    }
}

#[tokio::test]
async fn fubon_is_closed_but_kept_in_history() {
    let pool = pool().await;
    let (ids, snapshots) = import(&pool).await;

    let closed: Vec<(String, String)> =
        sqlx::query_as("SELECT name, closed_at FROM accounts WHERE status = 'closed'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        closed,
        [("短債基金A".to_string(), "2026-05-01".to_string())]
    );

    let fubon = db::accounts::get(&pool, ids["短債基金A"])
        .await
        .unwrap()
        .unwrap();
    assert!(fubon.survives_in(m("2026-04")));
    assert!(!fubon.survives_in(m("2026-05")));

    // 3、4 月的投資合計包含短債基金A
    for (month, fubon_amount) in [("2026-03", 50_812), ("2026-04", 51_036)] {
        let entries = db::snapshots::entries(&pool, snapshots[&m(month)])
            .await
            .unwrap();
        assert_eq!(entries[&fubon.id], fubon_amount, "{month}");
    }
}

#[tokio::test]
async fn closing_does_not_change_totals() {
    let pool = pool().await;
    let (ids, snapshots) = import(&pool).await;
    let april = snapshots[&m("2026-04")];
    let before = summary(&pool, april).await;

    // 把短債基金B 也封存在 2026-08：歷史合計不變
    db::accounts::close(&pool, ids["短債基金B"], m("2026-08"))
        .await
        .unwrap();
    assert_eq!(summary(&pool, april).await, before);
    assert_matches(&before, &EXPECTED[1]);
}

#[tokio::test]
async fn unfilled_amount_is_excluded() {
    let pool = pool().await;
    let (ids, snapshots) = import(&pool).await;
    let march = snapshots[&m("2026-03")];

    // 刪掉 3 月個股A的金額 → 個股A變成「未填」，投資合計少 152,300
    let tsmc = ids["個股A"];
    let entries = db::snapshots::entries(&pool, march).await.unwrap();
    let draft = SnapshotDraft {
        note: None,
        amounts: entries.into_iter().filter(|&(id, _)| id != tsmc).collect(),
        ..Default::default()
    };
    db::snapshots::update(&pool, march, &draft).await.unwrap();

    let s = summary(&pool, march).await;
    assert_eq!(s.category(Category::Investment), 385_085 - 152_300);
    assert_eq!(s.assets(), 542_086 - 152_300);
    assert_eq!(s.liabilities(), 223_370);
}
