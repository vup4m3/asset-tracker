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
}
