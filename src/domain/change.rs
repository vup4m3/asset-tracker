//! 月差異：一張快照與其上月快照之間的差（本月 − 上月）。
//!
//! 「未列入」與「未填」不等於 0：帳戶只在兩張快照都有金額時才算差異，
//! 否則以 [`AccountChange::New`]／[`AccountChange::Missing`] 標示，由畫面說明原因。
//! 合計的差異則照合計本身的定義：只比較兩張快照中實際存在的金額。

use super::account::Category;
use super::money::Ratio;
use super::summary::Summary;

/// 一個帳戶與上月快照相比的變化。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountChange {
    /// 兩張快照都有金額：本月 − 上月
    Delta(i64),
    /// 本月有金額，上月快照沒有（未列入或未填）
    New,
    /// 上月快照有金額，本月沒有（未列入或未填）
    Missing { previous: i64 },
}

/// 兩張都沒有金額時回傳 `None`。
pub fn account_change(current: Option<i64>, previous: Option<i64>) -> Option<AccountChange> {
    match (current, previous) {
        (Some(c), Some(p)) => Some(AccountChange::Delta(c - p)),
        (Some(_), None) => Some(AccountChange::New),
        (None, Some(p)) => Some(AccountChange::Missing { previous: p }),
        (None, None) => None,
    }
}

/// 主要變動：依差額絕對值由大到小取前 `n` 個；差額為 0 者不列入，同值維持輸入順序。
pub fn largest_changes<T>(items: impl IntoIterator<Item = (T, i64)>, n: usize) -> Vec<(T, i64)> {
    let mut items: Vec<(T, i64)> = items.into_iter().filter(|&(_, d)| d != 0).collect();
    items.sort_by_key(|&(_, d)| std::cmp::Reverse(d.unsigned_abs()));
    items.truncate(n);
    items
}

/// 兩張快照的彙總比較。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Comparison {
    pub current: Summary,
    pub previous: Summary,
}

/// 負債比的變化；兩張快照的負債比都有意義時才有。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatioChange {
    pub current: Ratio,
    pub previous: Ratio,
}

impl Comparison {
    pub fn category(&self, c: Category) -> i64 {
        self.current.category(c) - self.previous.category(c)
    }

    pub fn assets(&self) -> i64 {
        self.current.assets() - self.previous.assets()
    }

    pub fn liabilities(&self) -> i64 {
        self.current.liabilities() - self.previous.liabilities()
    }

    pub fn net_worth(&self) -> i64 {
        self.current.net_worth() - self.previous.net_worth()
    }

    /// 任一張的資產合計 ≤ 0（負債比顯示「—」）時為 `None`。
    pub fn debt_ratio(&self) -> Option<RatioChange> {
        Some(RatioChange {
            current: self.current.debt_ratio()?,
            previous: self.previous.debt_ratio()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::money::format_points;

    #[test]
    fn account_changes() {
        assert_eq!(
            account_change(Some(100), Some(130)),
            Some(AccountChange::Delta(-30))
        );
        assert_eq!(
            account_change(Some(0), Some(0)),
            Some(AccountChange::Delta(0))
        );
        assert_eq!(account_change(Some(5), None), Some(AccountChange::New));
        assert_eq!(
            account_change(None, Some(-5)),
            Some(AccountChange::Missing { previous: -5 })
        );
        assert_eq!(account_change(None, None), None);
    }

    #[test]
    fn largest_changes_by_magnitude() {
        let items = [("a", 10), ("b", -300), ("c", 0), ("d", 300), ("e", -5)];
        assert_eq!(
            largest_changes(items, 3),
            [("b", -300), ("d", 300), ("a", 10)]
        );
        assert_eq!(largest_changes([("c", 0)], 5), []);
        assert_eq!(largest_changes([("x", i64::MIN)], 1), [("x", i64::MIN)]);
    }

    #[test]
    fn summary_deltas() {
        // 驗收資料 2026-06 → 2026-07
        let previous = Summary::from_entries([
            (Category::Deposit, 131_281),
            (Category::Investment, 465_305),
            (Category::LongTermDebt, 255_360),
        ]);
        let current = Summary::from_entries([
            (Category::Deposit, 126_425),
            (Category::Investment, 440_710),
            (Category::LongTermDebt, 235_140),
        ]);
        let c = Comparison { current, previous };
        assert_eq!(c.category(Category::Deposit), -4_856);
        assert_eq!(c.category(Category::Crypto), 0);
        assert_eq!(c.assets(), 567_135 - 596_586);
        assert_eq!(c.liabilities(), -20_220);
        assert_eq!(c.net_worth(), 331_995 - 341_226);
        // 42.8% → 41.5%
        let r = c.debt_ratio().unwrap();
        assert_eq!(format_points(r.current, r.previous, 1), "-1.3 個百分點");
    }

    #[test]
    fn ratio_change_needs_both_ratios() {
        let previous = Summary::from_entries([(Category::LongTermDebt, 10)]);
        let current = Summary::from_entries([(Category::Deposit, 100)]);
        assert_eq!(Comparison { current, previous }.debt_ratio(), None);
    }
}
