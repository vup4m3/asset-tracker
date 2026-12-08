//! 資產配置：一張快照的資產依分類拆分，給圓餅圖使用。
//!
//! 扇形只能表示正數：小計為負的分類（例：透支）不畫進圖中，另外列出；
//! 小計為 0 的分類省略。佔比的分母是畫進圖中的分類加總，所以各扇形合計為 100%。

use super::account::{Category, Kind};
use super::money::Ratio;
use super::summary::Summary;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slice {
    pub category: Category,
    pub amount: i64,
    pub share: Ratio,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Allocation {
    /// 依分類固定順序（存款、投資、加密資產）
    pub slices: Vec<Slice>,
    /// 小計為負、未畫進圖中的分類
    pub excluded: Vec<(Category, i64)>,
}

impl Allocation {
    pub fn of_assets(summary: &Summary) -> Self {
        let categories = Kind::Asset.categories();
        let total: i64 = categories
            .iter()
            .map(|&c| summary.category(c))
            .filter(|&v| v > 0)
            .sum();
        let mut allocation = Self::default();
        for &category in categories {
            let amount = summary.category(category);
            if amount > 0 {
                allocation.slices.push(Slice {
                    category,
                    amount,
                    share: Ratio {
                        numerator: amount,
                        denominator: total,
                    },
                });
            } else if amount < 0 {
                allocation.excluded.push((category, amount));
            }
        }
        allocation
    }
}

/// 圓餅圖最多的扇形數（配色槽位數）；超過時把較小的部位合併為「其他」。
pub const MAX_PARTS: usize = 8;

/// 部位拆分的一塊（例：一個投資帳戶）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub label: String,
    pub amount: i64,
    pub share: Ratio,
    /// 配色槽位（1 起算），依輸入順序（帳戶顯示順序）指定；`None` = 其他
    pub series: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Breakdown {
    pub parts: Vec<Part>,
    /// 金額為負、未畫進圖中的部位
    pub excluded: Vec<(String, i64)>,
}

/// 把一個分類拆成各部位的佔比。`items` 依顯示順序排列；金額為 0 省略、為負不畫另外列出。
/// 超過 [`MAX_PARTS`] 塊時，保留最大的 `MAX_PARTS - 1` 塊（維持顯示順序），其餘合併為「其他」。
pub fn breakdown(items: Vec<(String, i64)>) -> Breakdown {
    let mut result = Breakdown::default();
    let mut positive = Vec::new();
    for (label, amount) in items {
        match amount.cmp(&0) {
            std::cmp::Ordering::Greater => positive.push((label, amount)),
            std::cmp::Ordering::Less => result.excluded.push((label, amount)),
            std::cmp::Ordering::Equal => {}
        }
    }
    let total: i64 = positive.iter().map(|(_, a)| a).sum();
    let share = |amount| Ratio {
        numerator: amount,
        denominator: total,
    };

    let kept: Vec<usize> = if positive.len() > MAX_PARTS {
        let mut by_size: Vec<usize> = (0..positive.len()).collect();
        // 同額時以顯示順序較前者優先，結果穩定
        by_size.sort_by_key(|&i| (std::cmp::Reverse(positive[i].1), i));
        let mut kept = by_size[..MAX_PARTS - 1].to_vec();
        kept.sort_unstable();
        kept
    } else {
        (0..positive.len()).collect()
    };

    let mut other = 0;
    for (i, (label, amount)) in positive.into_iter().enumerate() {
        match kept.iter().position(|&k| k == i) {
            Some(slot) => result.parts.push(Part {
                label,
                amount,
                share: share(amount),
                series: Some(slot + 1),
            }),
            None => other += amount,
        }
    }
    if other > 0 {
        result.parts.push(Part {
            label: "其他".to_string(),
            amount: other,
            share: share(other),
            series: None,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::money::format_percent;

    #[test]
    fn splits_assets_by_category_in_fixed_order() {
        let s = Summary::from_entries([
            (Category::Investment, 440_710),
            (Category::Deposit, 126_425),
            (Category::LongTermDebt, 193_760),
        ]);
        let a = Allocation::of_assets(&s);
        let cats: Vec<Category> = a.slices.iter().map(|s| s.category).collect();
        assert_eq!(cats, [Category::Deposit, Category::Investment]);
        assert_eq!(format_percent(a.slices[0].share, 1), "22.3%");
        assert_eq!(format_percent(a.slices[1].share, 1), "77.7%");
        assert!(a.excluded.is_empty());
    }

    #[test]
    fn excludes_negative_and_omits_zero() {
        let s = Summary::from_entries([
            (Category::Deposit, -5_000),
            (Category::Investment, 30_000),
            (Category::Crypto, 0),
        ]);
        let a = Allocation::of_assets(&s);
        assert_eq!(a.slices.len(), 1);
        assert_eq!(a.slices[0].share.denominator, 30_000);
        assert_eq!(a.excluded, [(Category::Deposit, -5_000)]);
    }

    #[test]
    fn empty_when_no_positive_assets() {
        let a = Allocation::of_assets(&Summary::from_entries([(Category::LongTermDebt, 100)]));
        assert!(a.slices.is_empty());
    }

    fn items(list: &[(&str, i64)]) -> Vec<(String, i64)> {
        list.iter().map(|&(l, a)| (l.to_string(), a)).collect()
    }

    #[test]
    fn breakdown_keeps_display_order_and_colors() {
        let b = breakdown(items(&[
            ("台股ETF", 168_450),
            ("美股ETF", 46_120),
            ("短債基金B", 61_340),
            ("個股A", 164_800),
        ]));
        let labels: Vec<&str> = b.parts.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["台股ETF", "美股ETF", "短債基金B", "個股A"]);
        let series: Vec<Option<usize>> = b.parts.iter().map(|p| p.series).collect();
        assert_eq!(series, [Some(1), Some(2), Some(3), Some(4)]);
        let shares: Vec<String> = b.parts.iter().map(|p| format_percent(p.share, 1)).collect();
        assert_eq!(shares, ["38.2%", "10.5%", "13.9%", "37.4%"]);
    }

    #[test]
    fn breakdown_excludes_negative_and_zero() {
        let b = breakdown(items(&[("A", 100), ("B", 0), ("C", -20), ("D", 300)]));
        assert_eq!(b.parts.len(), 2);
        assert_eq!(b.parts[1].share.denominator, 400);
        assert_eq!(b.excluded, items(&[("C", -20)]));
    }

    #[test]
    fn breakdown_folds_smallest_into_other() {
        // 10 個部位：金額 10, 20, …, 100；最小的 1、2、3 號（10+20+30）合併
        let list: Vec<(String, i64)> = (1..=10).map(|i| (format!("P{i}"), i * 10)).collect();
        let b = breakdown(list);
        assert_eq!(b.parts.len(), MAX_PARTS);
        let labels: Vec<&str> = b.parts.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["P4", "P5", "P6", "P7", "P8", "P9", "P10", "其他"]);
        assert_eq!(b.parts[7].amount, 60);
        assert_eq!(b.parts[7].series, None);
        assert_eq!(b.parts[6].series, Some(7));
        let total: i64 = b.parts.iter().map(|p| p.amount).sum();
        assert_eq!(total, 550);
    }

    #[test]
    fn breakdown_exactly_max_parts_has_no_other() {
        let list: Vec<(String, i64)> = (1..=8).map(|i| (format!("P{i}"), i)).collect();
        let b = breakdown(list);
        assert_eq!(b.parts.len(), 8);
        assert!(b.parts.iter().all(|p| p.series.is_some()));
    }
}
