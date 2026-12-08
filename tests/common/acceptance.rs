//! 驗收表（抄自 CLAUDE.md「驗收測試資料」，對應虛構範例 tests/fixtures/2026.xlsx）與比對函式，供各驗收測試共用。

use asset_tracker::db;
use asset_tracker::domain::account::Category;
use asset_tracker::domain::money::format_percent;
use asset_tracker::domain::summary::Summary;
use sqlx::SqlitePool;

pub struct Expected {
    pub month: &'static str,
    pub deposit: i64,
    pub investment: i64,
    pub assets: i64,
    pub short_term_debt: i64,
    pub long_term_debt: i64,
    pub liabilities: i64,
    pub net_worth: i64,
    pub debt_ratio: &'static str,
}

#[rustfmt::skip]
pub const EXPECTED: [Expected; 5] = [
    Expected { month: "2026-03", deposit: 157_001, investment: 385_085, assets: 542_086, short_term_debt: 21_870, long_term_debt: 201_500, liabilities: 223_370, net_worth: 318_716, debt_ratio: "41.2%" },
    Expected { month: "2026-04", deposit: 207_337, investment: 408_683, assets: 616_020, short_term_debt: 33_415, long_term_debt: 207_300, liabilities: 240_715, net_worth: 375_305, debt_ratio: "39.1%" },
    Expected { month: "2026-05", deposit: 141_189, investment: 429_082, assets: 570_271, short_term_debt: 47_210, long_term_debt: 203_880, liabilities: 251_090, net_worth: 319_181, debt_ratio: "44.0%" },
    Expected { month: "2026-06", deposit: 131_281, investment: 465_305, assets: 596_586, short_term_debt: 56_740, long_term_debt: 198_620, liabilities: 255_360, net_worth: 341_226, debt_ratio: "42.8%" },
    Expected { month: "2026-07", deposit: 126_425, investment: 440_710, assets: 567_135, short_term_debt: 41_380, long_term_debt: 193_760, liabilities: 235_140, net_worth: 331_995, debt_ratio: "41.5%" },
];

pub async fn summary(pool: &SqlitePool, snapshot_id: i64) -> Summary {
    Summary::from_entries(
        db::snapshots::categorized_entries(pool, snapshot_id)
            .await
            .unwrap(),
    )
}

pub fn assert_matches(s: &Summary, e: &Expected) {
    let actual = (
        s.category(Category::Deposit),
        s.category(Category::Investment),
        s.assets(),
        s.category(Category::ShortTermDebt),
        s.category(Category::LongTermDebt),
        s.liabilities(),
        s.net_worth(),
        s.debt_ratio().map(|r| format_percent(r, 1)),
    );
    let expected = (
        e.deposit,
        e.investment,
        e.assets,
        e.short_term_debt,
        e.long_term_debt,
        e.liabilities,
        e.net_worth,
        Some(e.debt_ratio.to_string()),
    );
    assert_eq!(actual, expected, "{}", e.month);
    assert_eq!(s.category(Category::Crypto), 0, "{}", e.month);
}
