//! 趨勢：所有快照的彙總，依月份排列；給折線圖使用。
//!
//! 快照可以跳月：從第一張到最後一張之間的每個月都列出，沒有快照的月份為 `None`，
//! 折線在那裡斷開，不補值。

use std::collections::BTreeMap;

use super::account::Category;
use super::month::Month;
use super::summary::Summary;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrendPoint {
    pub month: Month,
    /// `None` = 該月沒有快照
    pub summary: Option<Summary>,
}

/// `months`：所有快照的月份（含沒有任何金額的快照）；`entries`：（月份, 分類, 金額）。
pub fn monthly(months: &[Month], entries: &[(Month, Category, i64)]) -> Vec<TrendPoint> {
    let mut by_month: BTreeMap<Month, Vec<(Category, i64)>> =
        months.iter().map(|&m| (m, Vec::new())).collect();
    for &(month, category, amount) in entries {
        if let Some(list) = by_month.get_mut(&month) {
            list.push((category, amount));
        }
    }
    let (Some(&first), Some(&last)) = (by_month.keys().next(), by_month.keys().next_back()) else {
        return Vec::new();
    };

    let mut points = Vec::new();
    let mut month = first;
    while month <= last {
        points.push(TrendPoint {
            month,
            summary: by_month
                .get(&month)
                .map(|e| Summary::from_entries(e.iter().copied())),
        });
        month = month.next();
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    #[test]
    fn fills_skipped_months_with_none() {
        let months = [m("2026-05"), m("2026-02")];
        let entries = [
            (m("2026-02"), Category::Deposit, 100),
            (m("2026-02"), Category::LongTermDebt, 30),
            (m("2026-05"), Category::Deposit, 200),
        ];
        let points = monthly(&months, &entries);
        let labels: Vec<String> = points.iter().map(|p| p.month.to_string()).collect();
        assert_eq!(labels, ["2026-02", "2026-03", "2026-04", "2026-05"]);
        assert_eq!(points[0].summary.unwrap().net_worth(), 70);
        assert_eq!(points[1].summary, None);
        assert_eq!(points[2].summary, None);
        assert_eq!(points[3].summary.unwrap().assets(), 200);
    }

    #[test]
    fn crosses_year_and_keeps_empty_snapshots() {
        let points = monthly(&[m("2026-12"), m("2027-01")], &[]);
        assert_eq!(points.len(), 2);
        assert_eq!(points[1].month, m("2027-01"));
        assert_eq!(points[1].summary.unwrap().assets(), 0);
    }

    #[test]
    fn no_snapshots() {
        assert!(monthly(&[], &[]).is_empty());
    }
}
