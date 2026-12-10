//! 收盤價：解析、市值換算、何時該抓。價格只用來預填金額，不決定金額（docs/adr/0002）。
//!
//! 價格一律是整數，不用浮點數：台股為「分」（0.01 元）；BTC 為每 BTC 多少元。

use super::holding::Unit;
use super::money::format_amount;
use super::month::TAIPEI_UTC_OFFSET_SECS;
use super::time::LocalDateTime;

/// 每天抓取的時間（台北時間幾點）。
pub const FETCH_HOUR: i64 = 7;

/// 解析收盤價字串（例：`96.90`、`2,120.00`）為「分」；最多兩位小數、必須大於 0。
/// 無成交的 `""`、`---` 等回傳 `None`。
pub fn parse_price_cents(raw: &str) -> Option<i64> {
    let s: String = raw.trim().chars().filter(|&c| c != ',').collect();
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    if int.is_empty()
        || frac.len() > 2
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let int: i64 = int.parse().ok()?;
    let frac: i64 = format!("{frac:0<2}").parse().ok()?;
    let cents = int.checked_mul(100)?.checked_add(frac)?;
    (cents > 0).then_some(cents)
}

/// 民國日期 `YYYMMDD`（例：`1151209`）轉為 `YYYY-MM-DD`。
pub fn parse_roc_date(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if !(6..=7).contains(&raw.len()) || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (y, md) = raw.split_at(raw.len() - 4);
    let year: i32 = y.parse::<i32>().ok()? + 1911;
    let month: u32 = md[..2].parse().ok()?;
    let day: u32 = md[2..].parse().ok()?;
    let m = super::month::Month::new(year, month)?;
    (1..=m.days_in_month())
        .contains(&day)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// 解析十進位價格字串（例：`1595045.3`），四捨五入（遠離 0）到整數元，只進位一次；必須大於 0。
pub fn parse_price_rounded(raw: &str) -> Option<i64> {
    let s = raw.trim();
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if int.is_empty()
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let int: i64 = int.parse().ok()?;
    let round_up = frac.as_bytes().first().is_some_and(|&d| d >= b'5');
    let v = int.checked_add(i64::from(round_up))?;
    (v > 0).then_some(v)
}

/// 價格顯示：台股 `9690` → `96.90`；BTC `1594057` → `1,594,057`。
pub fn format_price(unit: Unit, price: i64) -> String {
    match unit {
        Unit::Shares => format!("{}.{:02}", format_amount(price / 100), (price % 100).abs()),
        Unit::Sats => format_amount(price),
    }
}

/// 市值 = 數量 × 價格，四捨五入（遠離 0）到元，只進位一次。
/// 台股：股數 × 分 ÷ 100；BTC：sats × 每 BTC 元 ÷ 10⁸。
pub fn market_value(unit: Unit, quantity: i64, price: i64) -> Option<i64> {
    let divisor: i128 = match unit {
        Unit::Shares => 100,
        Unit::Sats => 100_000_000,
    };
    let v = i128::from(quantity) * i128::from(price);
    let rounded = (2 * v.abs() + divisor) / (2 * divisor) * v.signum();
    i64::try_from(rounded).ok()
}

/// 最近一個抓取時點（今天或昨天的 07:00，台北時間）。
fn latest_boundary(now_unix: i64) -> LocalDateTime {
    let local = now_unix + TAIPEI_UTC_OFFSET_SECS;
    let mut boundary = local.div_euclid(86_400) * 86_400 + FETCH_HOUR * 3600;
    if local < boundary {
        boundary -= 86_400;
    }
    LocalDateTime::from_unix_secs(boundary - TAIPEI_UTC_OFFSET_SECS, TAIPEI_UTC_OFFSET_SECS)
}

/// 是否該抓：上次成功早於最近一個 07:00（從沒成功過也算）。
/// `last_success` 為 `LocalDateTime::iso8601()` 格式的台北時間，可直接以字串比較。
pub fn fetch_due(last_success: Option<&str>, now_unix: i64) -> bool {
    let boundary = latest_boundary(now_unix).iso8601();
    last_success.is_none_or(|t| t < boundary.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_prices() {
        assert_eq!(parse_price_cents("96.90"), Some(9_690));
        assert_eq!(parse_price_cents(" 2,120.00 "), Some(212_000));
        assert_eq!(parse_price_cents("26.5"), Some(2_650));
        assert_eq!(parse_price_cents("15"), Some(1_500));
        for bad in [
            "", " ---", "--", "0.00", "-1.00", "1.234", "abc", "1.2.3", ".5",
        ] {
            assert_eq!(parse_price_cents(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn parses_roc_dates() {
        assert_eq!(parse_roc_date("1151209").as_deref(), Some("2026-12-09"));
        assert_eq!(parse_roc_date("990101").as_deref(), Some("2010-01-01"));
        assert_eq!(parse_roc_date("1150230"), None);
        assert_eq!(parse_roc_date("115/12/09"), None);
        assert_eq!(parse_roc_date(""), None);
    }

    #[test]
    fn parses_rounded_prices() {
        assert_eq!(parse_price_rounded("1595045.3"), Some(1_595_045));
        assert_eq!(parse_price_rounded("1594057.50000000"), Some(1_594_058));
        assert_eq!(parse_price_rounded("1594057.49999999"), Some(1_594_057));
        assert_eq!(parse_price_rounded("1594057"), Some(1_594_057));
        for bad in ["", "-1", "0.4", "1,000", "abc", "1.2.3"] {
            assert_eq!(parse_price_rounded(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn formats_prices() {
        assert_eq!(format_price(Unit::Shares, 9_690), "96.90");
        assert_eq!(format_price(Unit::Shares, 212_000), "2,120.00");
        assert_eq!(format_price(Unit::Shares, 5), "0.05");
        assert_eq!(format_price(Unit::Sats, 1_594_057), "1,594,057");
    }

    #[test]
    fn market_value_rounds_once() {
        let s = Unit::Shares;
        assert_eq!(market_value(s, 1_000, 9_690), Some(96_900));
        // 3 股 × 33.33 = 99.99
        assert_eq!(market_value(s, 3, 3_333), Some(100));
        // 1 股 × 0.50 = 0.5 → 1（遠離 0）
        assert_eq!(market_value(s, 1, 50), Some(1));
        assert_eq!(market_value(s, 1, 49), Some(0));
        assert_eq!(market_value(s, 0, 9_690), Some(0));
        assert_eq!(market_value(s, i64::MAX, i64::MAX), None);
        // 0.0123 BTC × 1,594,057 = 19,606.9…
        assert_eq!(market_value(Unit::Sats, 1_230_000, 1_594_057), Some(19_607));
        // 1 sat × 50,000,000 = 0.5 → 1
        assert_eq!(market_value(Unit::Sats, 1, 50_000_000), Some(1));
    }

    #[test]
    fn fetch_is_due_after_seven_am() {
        // 2026-12-10T22:00:00Z = 台北 12-11 06:00；最近的 07:00 是 12-10 07:00
        let before_seven = 1_796_940_000;
        assert!(fetch_due(None, before_seven));
        assert!(!fetch_due(Some("2026-12-10T07:05:00+08:00"), before_seven));
        assert!(fetch_due(Some("2026-12-10T06:59:59+08:00"), before_seven));
        // 一小時後（台北 07:00）：12-10 抓過的要重抓
        let seven = before_seven + 3_600;
        assert!(fetch_due(Some("2026-12-10T07:05:00+08:00"), seven));
        assert!(!fetch_due(Some("2026-12-11T07:00:00+08:00"), seven));
    }
}
