//! 金額：新台幣整數元（`i64`）的輸入解析與顯示。

/// 金額絕對值上限：1 兆元，超過視為輸入錯誤。
pub const AMOUNT_LIMIT: i64 = 1_000_000_000_000;

/// 解析使用者輸入的金額。空白輸入回傳 `Ok(None)`。
///
/// 接受千分位逗號、空白、前置負號，以及全形數字／逗號／負號／空白。
pub fn parse_amount(raw: &str) -> Result<Option<i64>, String> {
    let normalized: String = raw
        .chars()
        .filter_map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32),
            '－' | '−' => Some('-'),
            ',' | '，' => None,
            c if c.is_whitespace() => None,
            c => Some(c),
        })
        .collect();
    if normalized.is_empty() {
        return Ok(None);
    }
    let (negative, digits) = match normalized.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, normalized.as_str()),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err("請輸入整數金額".into());
    }
    let too_large = || format!("金額超過上限（{} 元）", format_amount(AMOUNT_LIMIT));
    let value: i64 = digits.parse().map_err(|_| too_large())?;
    if value > AMOUNT_LIMIT {
        return Err(too_large());
    }
    Ok(Some(if negative { -value } else { value }))
}

/// 加千分位：`123456` → `123,456`，`-1234` → `-1,234`。
pub fn format_amount(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if value < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 差額加上正負號：`1234` → `+1,234`，`-1234` → `-1,234`，`0` → `0`。
pub fn format_signed_amount(value: i64) -> String {
    if value > 0 {
        format!("+{}", format_amount(value))
    } else {
        format_amount(value)
    }
}

/// 兩個比率相差幾個百分點（`current − previous`），帶正負號，四捨五入（遠離 0）只進位一次。
/// 例：42.80% → 41.46% 為 `-1.3 個百分點`。數值大到無法計算時（遠超金額上限）顯示「—」。
pub fn format_points(current: Ratio, previous: Ratio, decimals: u32) -> String {
    // a/b − c/d = (a·d − c·b) / (b·d)；以 i128 計算避免溢位
    let (a, b) = (
        i128::from(current.numerator),
        i128::from(current.denominator),
    );
    let (c, d) = (
        i128::from(previous.numerator),
        i128::from(previous.denominator),
    );
    let scale = 10_i128.pow(decimals);
    let terms = || {
        let num = a
            .checked_mul(d)?
            .checked_sub(c.checked_mul(b)?)?
            .checked_mul(100 * scale)?;
        let den = b.checked_mul(d)?;
        // 下面的 2·|num| + den 也不能溢位
        num.checked_abs()?.checked_mul(2)?.checked_add(den)?;
        Some((num, den))
    };
    let Some((num, den)) = terms() else {
        return "—".to_string();
    };
    let rounded = (2 * num.abs() + den) / (2 * den);
    let sign = match (num.signum(), rounded) {
        (_, 0) => "",
        (-1, _) => "-",
        _ => "+",
    };
    let (int, frac) = (rounded / scale, rounded % scale);
    if decimals == 0 {
        format!("{sign}{int} 個百分點")
    } else {
        format!(
            "{sign}{int}.{frac:0width$} 個百分點",
            width = decimals as usize
        )
    }
}

/// 比率的分子與分母（分母 > 0）。不存進資料庫，只在顯示時格式化。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ratio {
    pub numerator: i64,
    pub denominator: i64,
}

/// 以百分比顯示比率，四捨五入（遠離 0）到小數點後 `decimals` 位，只進位一次。
/// 例：223,370 / 542,086 → `41.2%`。
pub fn format_percent(ratio: Ratio, decimals: u32) -> String {
    let scale = 10_i128.pow(decimals);
    let num = i128::from(ratio.numerator) * 100 * scale;
    let den = i128::from(ratio.denominator);
    let rounded = (2 * num.abs() + den) / (2 * den);
    let sign = if num < 0 && rounded != 0 { "-" } else { "" };
    let (int, frac) = (rounded / scale, rounded % scale);
    if decimals == 0 {
        format!("{sign}{int}%")
    } else {
        format!("{sign}{int}.{frac:0width$}%", width = decimals as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_forms() {
        assert_eq!(parse_amount("123456"), Ok(Some(123_456)));
        assert_eq!(parse_amount(" 123,456 "), Ok(Some(123_456)));
        assert_eq!(parse_amount("-1,234"), Ok(Some(-1_234)));
        assert_eq!(parse_amount("0"), Ok(Some(0)));
        assert_eq!(parse_amount("1 000"), Ok(Some(1_000)));
    }

    #[test]
    fn parses_full_width() {
        assert_eq!(parse_amount("１２３，４５６"), Ok(Some(123_456)));
        assert_eq!(parse_amount("－５００"), Ok(Some(-500)));
        assert_eq!(parse_amount("\u{3000}７\u{3000}"), Ok(Some(7)));
    }

    #[test]
    fn empty_is_none() {
        assert_eq!(parse_amount(""), Ok(None));
        assert_eq!(parse_amount("  "), Ok(None));
        assert_eq!(parse_amount(" , "), Ok(None));
    }

    #[test]
    fn rejects_non_integers() {
        for bad in ["1.5", "abc", "12元", "-", "--5", "5-", "+5", "1e6"] {
            assert_eq!(parse_amount(bad), Err("請輸入整數金額".into()), "{bad}");
        }
    }

    #[test]
    fn enforces_limit() {
        assert_eq!(parse_amount("1000000000000"), Ok(Some(AMOUNT_LIMIT)));
        assert_eq!(parse_amount("-1000000000000"), Ok(Some(-AMOUNT_LIMIT)));
        assert!(parse_amount("1000000000001").is_err());
        assert!(parse_amount("99999999999999999999999").is_err());
    }

    #[test]
    fn formats_with_thousands_separator() {
        assert_eq!(format_amount(123_456), "123,456");
        assert_eq!(format_amount(542_086), "542,086");
        assert_eq!(format_amount(345), "345");
        assert_eq!(format_amount(1_000), "1,000");
        assert_eq!(format_amount(0), "0");
        assert_eq!(format_amount(-1_234_567), "-1,234,567");
        assert_eq!(format_amount(i64::MIN), "-9,223,372,036,854,775,808");
    }

    fn ratio(numerator: i64, denominator: i64) -> Ratio {
        Ratio {
            numerator,
            denominator,
        }
    }

    #[test]
    fn formats_percent() {
        assert_eq!(format_percent(ratio(223_370, 542_086), 1), "41.2%");
        assert_eq!(format_percent(ratio(380, 1_000), 1), "38.0%");
        assert_eq!(format_percent(ratio(1, 2), 0), "50%");
        assert_eq!(format_percent(ratio(1, 3), 2), "33.33%");
        assert_eq!(format_percent(ratio(0, 5), 1), "0.0%");
        assert_eq!(format_percent(ratio(-1, 200), 1), "-0.5%");
        assert_eq!(format_percent(ratio(5, 2), 1), "250.0%");
    }

    #[test]
    fn percent_rounds_once() {
        // 39.2497%：先轉基點（3925）再進位會得到 39.3%，正確是 39.2%
        assert_eq!(format_percent(ratio(392_497, 1_000_000), 1), "39.2%");
        // 恰好一半：遠離 0
        assert_eq!(format_percent(ratio(3_925, 10_000), 1), "39.3%");
        assert_eq!(format_percent(ratio(-3_925, 10_000), 1), "-39.3%");
        // 極小的負數進位為 0 時不顯示負號
        assert_eq!(format_percent(ratio(-1, 1_000_000), 1), "0.0%");
    }

    #[test]
    fn formats_signed_amount() {
        assert_eq!(format_signed_amount(1_234), "+1,234");
        assert_eq!(format_signed_amount(-1_234), "-1,234");
        assert_eq!(format_signed_amount(0), "0");
    }

    #[test]
    fn formats_points() {
        assert_eq!(format_points(ratio(1, 2), ratio(1, 4), 1), "+25.0 個百分點");
        assert_eq!(format_points(ratio(1, 4), ratio(1, 2), 0), "-25 個百分點");
        assert_eq!(
            format_points(ratio(3, 10), ratio(30, 100), 1),
            "0.0 個百分點"
        );
        // 恰好 0.05 個百分點：遠離 0
        assert_eq!(
            format_points(ratio(4_005, 10_000), ratio(4, 10), 1),
            "+0.1 個百分點"
        );
        assert_eq!(
            format_points(ratio(3_995, 10_000), ratio(4, 10), 1),
            "-0.1 個百分點"
        );
        // 極小的差異進位為 0 時不顯示正負號
        assert_eq!(
            format_points(ratio(1, 1_000_000), ratio(0, 1), 1),
            "0.0 個百分點"
        );
        // 只進位一次：兩邊各自四捨五入後相減會得到 0.1
        // 0.4049… − 0.4000 = 0.049… 個百分點 → 0.0
        assert_eq!(
            format_points(ratio(40_049, 100_000), ratio(4, 10), 1),
            "0.0 個百分點"
        );
        assert_eq!(
            format_points(ratio(i64::MAX, i64::MAX), ratio(i64::MIN, i64::MAX), 1),
            "—"
        );
        assert_eq!(
            format_points(ratio(1_000_000_000_000_000, 1), ratio(0, 1), 0),
            "+100000000000000000 個百分點"
        );
    }

    #[test]
    fn percent_handles_extremes() {
        assert_eq!(
            format_percent(ratio(i64::MAX, 1), 0),
            format!("{}%", i128::from(i64::MAX) * 100)
        );
        assert_eq!(format_percent(ratio(i64::MIN, i64::MAX), 1), "-100.0%");
    }
}
