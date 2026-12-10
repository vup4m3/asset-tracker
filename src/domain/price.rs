//! 收盤價：解析、市值換算、何時該抓。價格只用來預填金額，不決定金額（docs/adr/0002）。
//!
//! 台股價格以整數「分」（0.01 元）表示，不用浮點數。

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

/// 價格顯示：`9690` → `96.90`，`212000` → `2,120.00`。
pub fn format_price(cents: i64) -> String {
    format!("{}.{:02}", format_amount(cents / 100), (cents % 100).abs())
}

/// 市值 = 股數 × 收盤價，四捨五入（遠離 0）到元，只進位一次。
pub fn market_value(quantity: i64, price_cents: i64) -> Option<i64> {
    let v = i128::from(quantity) * i128::from(price_cents);
    let rounded = (2 * v.abs() + 100) / 200 * v.signum();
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
    fn formats_prices() {
        assert_eq!(format_price(9_690), "96.90");
        assert_eq!(format_price(212_000), "2,120.00");
        assert_eq!(format_price(5), "0.05");
    }

    #[test]
    fn market_value_rounds_once() {
        assert_eq!(market_value(1_000, 9_690), Some(96_900));
        // 3 股 × 33.33 = 99.99
        assert_eq!(market_value(3, 3_333), Some(100));
        // 1 股 × 0.50 = 0.5 → 1（遠離 0）
        assert_eq!(market_value(1, 50), Some(1));
        assert_eq!(market_value(1, 49), Some(0));
        assert_eq!(market_value(0, 9_690), Some(0));
        assert_eq!(market_value(i64::MAX, i64::MAX), None);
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
