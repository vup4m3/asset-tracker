//! 持股：標的、每張快照的股數與投入成本，以及由此推導的分析。
//! 規則見 docs/adr/0002 與 GLOSSARY.md（標的、持股、投入成本、實際投入 / 市值變動、未實現損益）。
//!
//! 持股不決定金額：金額仍由使用者填寫，這裡只用金額與持股做分析。

use super::account::Category;
use super::money::{format_amount, parse_amount};

/// 標的代號長度（台灣上市櫃證券，例：0050、2330、00679B）。
const SYMBOL_LEN: std::ops::RangeInclusive<usize> = 4..=6;

/// 加密資產唯一支援的標的。
pub const BTC: &str = "BTC";

/// 持股數量的單位，由分類決定：投資為「股」，加密資產（BTC）為 sats。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Shares,
    Sats,
}

impl Unit {
    /// 可以設定標的的分類才有單位。
    pub fn of(category: Category) -> Option<Unit> {
        match category {
            Category::Investment => Some(Unit::Shares),
            Category::Crypto => Some(Unit::Sats),
            _ => None,
        }
    }

    /// 數量欄位的名稱：股數／數量（sats）
    pub fn label(self) -> &'static str {
        match self {
            Unit::Shares => "股數",
            Unit::Sats => "數量（sats）",
        }
    }

    /// 錯誤訊息用的名詞：股數／數量
    pub fn noun(self) -> &'static str {
        match self {
            Unit::Shares => "股數",
            Unit::Sats => "數量",
        }
    }

    /// 數量後面的單位：股／sats
    pub fn suffix(self) -> &'static str {
        match self {
            Unit::Shares => "股",
            Unit::Sats => "sats",
        }
    }

    /// 平均成本的欄位名稱
    pub fn average_label(self) -> &'static str {
        match self {
            Unit::Shares => "平均成本",
            Unit::Sats => "平均成本（每 BTC）",
        }
    }
}

/// 驗證並正規化標的（去空白、轉大寫）。空白輸入為 `Ok(None)`。
pub fn parse_symbol(category: Category, raw: &str) -> Result<Option<String>, String> {
    let symbol = raw.trim().to_ascii_uppercase();
    if symbol.is_empty() {
        return Ok(None);
    }
    match category {
        Category::Investment => {
            if SYMBOL_LEN.contains(&symbol.len())
                && symbol.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                Ok(Some(symbol))
            } else {
                Err("請輸入台灣上市櫃代號（4～6 碼英數字，例：0050、00679B）".into())
            }
        }
        Category::Crypto if symbol == BTC => Ok(Some(symbol)),
        Category::Crypto => Err("加密資產目前只支援 BTC".into()),
        _ => Err(format!("「{}」分類不能設定標的", category.as_str())),
    }
}

/// 一個帳戶在一張快照中的持股。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Holding {
    /// 數量：股數；BTC 為 sats
    pub quantity: i64,
    /// 投入成本（元）
    pub cost: i64,
}

/// 解析股數或投入成本：非負整數，格式同金額（千分位、全形）。空白為 `Ok(None)`。
pub fn parse_non_negative(raw: &str) -> Result<Option<i64>, String> {
    match parse_amount(raw)? {
        Some(v) if v < 0 => Err("不能為負數".into()),
        v => Ok(v),
    }
}

/// 平均成本，四捨五入（遠離 0）只進位一次；數量為 0 時為 `None`。
/// 股：投入成本 ÷ 股數，到小數兩位；BTC：投入成本 ÷ sats × 10⁸，即每 BTC 多少元，到整數。
pub fn format_average_cost(unit: Unit, h: Holding) -> Option<String> {
    if h.quantity <= 0 {
        return None;
    }
    let den = i128::from(h.quantity);
    match unit {
        Unit::Shares => {
            let num = i128::from(h.cost) * 100;
            let rounded = (2 * num + den) / (2 * den);
            let int = i64::try_from(rounded / 100).ok()?;
            Some(format!("{}.{:02}", format_amount(int), rounded % 100))
        }
        Unit::Sats => {
            let num = i128::from(h.cost) * 100_000_000;
            let rounded = (2 * num + den) / (2 * den);
            Some(format_amount(i64::try_from(rounded).ok()?))
        }
    }
}

/// 未實現損益 = 金額 − 投入成本。
pub fn unrealized(amount: i64, h: Holding) -> i64 {
    amount - h.cost
}

/// 兩張快照之間的金額差，拆成實際投入與市值變動。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Flow {
    /// 實際投入 = 投入成本的差
    pub invested: i64,
    /// 市值變動 = 金額差 − 實際投入
    pub market: i64,
}

impl Flow {
    /// `current` / `previous`：（金額, 持股）。
    pub fn between(current: (i64, Holding), previous: (i64, Holding)) -> Self {
        let invested = current.1.cost - previous.1.cost;
        Self {
            invested,
            market: (current.0 - previous.0) - invested,
        }
    }
}

/// 一個分類中有標的的帳戶，彙總後的實際投入與市值變動。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FlowSummary {
    pub flow: Flow,
    /// 計入的帳戶數（兩張快照都有金額與持股）
    pub counted: usize,
    /// 未計入的帳戶數（任一張缺金額或持股）
    pub excluded: usize,
}

/// 每個有標的的帳戶傳入（本月的金額與持股, 上月快照的金額與持股），缺的一邊為 `None`。
pub fn summarize_flows(
    positions: impl IntoIterator<Item = (Option<(i64, Holding)>, Option<(i64, Holding)>)>,
) -> FlowSummary {
    let mut s = FlowSummary::default();
    for (current, previous) in positions {
        match (current, previous) {
            (Some(c), Some(p)) => {
                let f = Flow::between(c, p);
                s.flow.invested += f.invested;
                s.flow.market += f.market;
                s.counted += 1;
            }
            _ => s.excluded += 1,
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(quantity: i64, cost: i64) -> Holding {
        Holding { quantity, cost }
    }

    #[test]
    fn symbols() {
        let inv = Category::Investment;
        assert_eq!(parse_symbol(inv, " 0050 "), Ok(Some("0050".into())));
        assert_eq!(parse_symbol(inv, "00679b"), Ok(Some("00679B".into())));
        assert_eq!(parse_symbol(inv, ""), Ok(None));
        for bad in ["005", "1234567", "00-50", "台積電"] {
            assert!(parse_symbol(inv, bad).is_err(), "{bad}");
        }
        assert!(parse_symbol(Category::Deposit, "0050").is_err());
        assert_eq!(
            parse_symbol(Category::Crypto, " btc "),
            Ok(Some("BTC".into()))
        );
        assert!(parse_symbol(Category::Crypto, "ETH").is_err());
        assert_eq!(parse_symbol(Category::Deposit, " "), Ok(None));
    }

    #[test]
    fn non_negative_numbers() {
        assert_eq!(parse_non_negative("1,000"), Ok(Some(1_000)));
        assert_eq!(parse_non_negative("０"), Ok(Some(0)));
        assert_eq!(parse_non_negative(""), Ok(None));
        assert!(parse_non_negative("-1").is_err());
        assert!(parse_non_negative("1.5").is_err());
    }

    #[test]
    fn average_cost() {
        assert_eq!(
            format_average_cost(Unit::Shares, h(1_000, 96_900)).as_deref(),
            Some("96.90")
        );
        assert_eq!(
            format_average_cost(Unit::Shares, h(3, 100)).as_deref(),
            Some("33.33")
        );
        assert_eq!(
            format_average_cost(Unit::Shares, h(3, 200)).as_deref(),
            Some("66.67")
        );
        // 恰好一半：遠離 0
        assert_eq!(
            format_average_cost(Unit::Shares, h(8, 1)).as_deref(),
            Some("0.13")
        );
        assert_eq!(
            format_average_cost(Unit::Shares, h(1, 1_234_567)).as_deref(),
            Some("1,234,567.00")
        );
        assert_eq!(format_average_cost(Unit::Shares, h(0, 500)), None);
        // 0.01 BTC 花了 15,000 元 → 每 BTC 1,500,000
        assert_eq!(
            format_average_cost(Unit::Sats, h(1_000_000, 15_000)).as_deref(),
            Some("1,500,000")
        );
        assert_eq!(
            format_average_cost(Unit::Sats, h(3, 1)).as_deref(),
            Some("33,333,333")
        );
    }

    #[test]
    fn flow_splits_change_into_invested_and_market() {
        // 上月 1,000 股、成本 90,000、市值 95,000；本月加碼到 1,500 股、成本 140,000、市值 150,000
        let f = Flow::between((150_000, h(1_500, 140_000)), (95_000, h(1_000, 90_000)));
        assert_eq!(f.invested, 50_000);
        assert_eq!(f.market, 5_000);
        // 賣光：股數 0、成本 0
        let f = Flow::between((0, h(0, 0)), (95_000, h(1_000, 90_000)));
        assert_eq!(
            f,
            Flow {
                invested: -90_000,
                market: -5_000
            }
        );
        assert_eq!(unrealized(150_000, h(1_500, 140_000)), 10_000);
    }

    #[test]
    fn summary_counts_only_complete_pairs() {
        let s = summarize_flows([
            (Some((110, h(10, 100))), Some((100, h(10, 100)))),
            (Some((300, h(3, 250))), Some((180, h(2, 150)))),
            (Some((50, h(1, 50))), None),
            (None, Some((10, h(1, 10)))),
        ]);
        assert_eq!(
            s.flow,
            Flow {
                invested: 100,
                market: 30
            }
        );
        assert_eq!((s.counted, s.excluded), (2, 2));
    }
}
