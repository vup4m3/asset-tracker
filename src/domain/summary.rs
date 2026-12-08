//! 彙總：一張快照的分類小計、資產合計、債務合計、淨資產、負債比。
//! 定義見 CLAUDE.md「彙總定義」與 GLOSSARY.md。

use super::account::{Category, Kind};
use super::money::Ratio;

/// 一張快照的彙總。只存五個分類小計，其他合計皆由小計推導。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    by_category: [i64; Category::ALL.len()],
}

impl Summary {
    /// 由快照中實際存在的金額（分類, 金額）加總；未填與未列入的帳戶不會出現在輸入中。
    pub fn from_entries(entries: impl IntoIterator<Item = (Category, i64)>) -> Self {
        let mut s = Self::default();
        for (category, amount) in entries {
            s.by_category[category.index()] += amount;
        }
        s
    }

    /// 分類小計：存款合計、投資合計、加密資產合計、近期債務合計、長期債務合計。
    pub fn category(&self, c: Category) -> i64 {
        self.by_category[c.index()]
    }

    fn kind_total(&self, kind: Kind) -> i64 {
        kind.categories().iter().map(|&c| self.category(c)).sum()
    }

    /// 資產合計 = 存款 + 投資 + 加密資產。
    pub fn assets(&self) -> i64 {
        self.kind_total(Kind::Asset)
    }

    /// 債務合計 = 近期債務 + 長期債務。
    pub fn liabilities(&self) -> i64 {
        self.kind_total(Kind::Liability)
    }

    /// 淨資產 = 資產合計 − 債務合計。
    pub fn net_worth(&self) -> i64 {
        self.assets() - self.liabilities()
    }

    /// 負債比 = 債務合計 ÷ 資產合計；資產合計 ≤ 0 時無意義，回傳 `None`（顯示「—」）。
    pub fn debt_ratio(&self) -> Option<Ratio> {
        let assets = self.assets();
        (assets > 0).then(|| Ratio {
            numerator: self.liabilities(),
            denominator: assets,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::money::format_percent;

    #[test]
    fn empty_snapshot() {
        let s = Summary::from_entries([]);
        assert_eq!((s.assets(), s.liabilities(), s.net_worth()), (0, 0, 0));
        assert_eq!(s.debt_ratio(), None);
    }

    #[test]
    fn totals_by_category_and_kind() {
        let s = Summary::from_entries([
            (Category::Deposit, 123_456),
            (Category::Deposit, 345),
            (Category::Investment, 152_300),
            (Category::Crypto, 10_000),
            (Category::ShortTermDebt, 21_870),
            (Category::LongTermDebt, 201_500),
        ]);
        assert_eq!(s.category(Category::Deposit), 123_801);
        assert_eq!(s.category(Category::Crypto), 10_000);
        assert_eq!(s.assets(), 286_101);
        assert_eq!(s.liabilities(), 223_370);
        assert_eq!(s.net_worth(), 62_731);
        assert_eq!(
            s.debt_ratio(),
            Some(Ratio {
                numerator: 223_370,
                denominator: 286_101
            })
        );
    }

    #[test]
    fn negative_amounts() {
        // 信用卡溢繳：債務為負，負債比照實顯示
        let s = Summary::from_entries([(Category::Deposit, 1_000), (Category::ShortTermDebt, -50)]);
        assert_eq!(s.net_worth(), 1_050);
        assert_eq!(
            s.debt_ratio().map(|r| format_percent(r, 1)).as_deref(),
            Some("-5.0%")
        );

        // 資產合計為負：負債比無意義
        let s = Summary::from_entries([(Category::Deposit, -10), (Category::LongTermDebt, 500)]);
        assert_eq!(s.assets(), -10);
        assert_eq!(s.debt_ratio(), None);
    }
}
