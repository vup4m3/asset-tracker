//! 債務細節：年利率、每月應繳、繳款日，以及由此推導的預估還清日與繳款提醒。
//! 只存目前值、不留歷史；名詞見 GLOSSARY.md（年利率 / 每月應繳 / 繳款日、預估還清日）。
//!
//! 一律用整數運算：年利率以 0.001% 為單位（`15%` 存 `15000`），利息四捨五入（遠離 0）到元。

use super::account::{Account, Kind};
use super::form::FieldErrors;
use super::money::parse_amount;
use super::month::Month;

/// 年利率上限：100%（以 0.001% 為單位）。
const RATE_LIMIT: i64 = 100_000;
/// 預估還清最多模擬幾個月（50 年）。
const PAYOFF_MAX_MONTHS: u32 = 600;
/// 繳款日前幾天開始提醒（含當天）。
pub const REMIND_DAYS: u32 = 3;

/// 債務帳戶的還款條件；三項都選填。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DebtTerms {
    /// 年利率，單位 0.001%
    pub rate: Option<i64>,
    /// 每月應繳（元）
    pub payment: Option<i64>,
    /// 繳款日 1～31；該月沒有這一天時為月底
    pub due_day: Option<u32>,
}

impl DebtTerms {
    pub fn is_empty(&self) -> bool {
        *self == DebtTerms::default()
    }
}

/// 表單的原始輸入。
#[derive(Debug, Clone, Copy, Default)]
pub struct DebtInput<'a> {
    pub rate: &'a str,
    pub payment: &'a str,
    pub due_day: &'a str,
}

/// 解析年利率：`15`、`2.345`（%，最多三位小數），也接受結尾的 `%` 與全形數字。空白為 `Ok(None)`。
pub fn parse_rate(raw: &str) -> Result<Option<i64>, String> {
    let s: String = raw
        .trim()
        .trim_end_matches(['%', '％'])
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
            '．' => '.',
            c => c,
        })
        .collect();
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let invalid = || "請輸入年利率（%），最多三位小數，例：15 或 2.345".to_string();
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if int.is_empty()
        || int.len() > 3
        || frac.len() > 3
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    let int: i64 = int.parse().map_err(|_| invalid())?;
    let frac: i64 = format!("{frac:0<3}").parse().map_err(|_| invalid())?;
    let rate = int * 1000 + frac;
    if rate > RATE_LIMIT {
        return Err("年利率不能超過 100%".into());
    }
    Ok(Some(rate))
}

/// 年利率的數字部分（表單與備份用）：`15000` → `15`，`2345` → `2.345`，`2500` → `2.5`。
pub fn rate_number(rate: i64) -> String {
    let frac = format!("{:03}", rate % 1000);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        format!("{}", rate / 1000)
    } else {
        format!("{}.{frac}", rate / 1000)
    }
}

/// 年利率顯示：`2345` → `2.345%`。
pub fn format_rate(rate: i64) -> String {
    format!("{}%", rate_number(rate))
}

/// 驗證還款條件；錯誤放在 `rate` / `payment` / `due_day` 欄位。
pub fn validate(input: DebtInput, errors: &mut FieldErrors) -> DebtTerms {
    let rate = parse_rate(input.rate).unwrap_or_else(|e| {
        errors.add("rate", e);
        None
    });
    let payment = match parse_amount(input.payment) {
        Ok(Some(p)) if p <= 0 => {
            errors.add("payment", "每月應繳必須大於 0");
            None
        }
        Ok(p) => p,
        Err(e) => {
            errors.add("payment", e);
            None
        }
    };
    let due_day = match input.due_day.trim() {
        "" => None,
        s => match s.parse::<u32>() {
            Ok(d @ 1..=31) => Some(d),
            _ => {
                errors.add("due_day", "繳款日請輸入 1～31");
                None
            }
        },
    };
    DebtTerms {
        rate,
        payment,
        due_day,
    }
}

/// 一個月的利息 = 餘額 × 年利率 ÷ 12，四捨五入（遠離 0）到元，只進位一次。
pub fn monthly_interest(balance: i64, rate: i64) -> i64 {
    let num = i128::from(balance) * i128::from(rate);
    let den: i128 = 100 * 1000 * 12;
    let rounded = (2 * num.abs() + den) / (2 * den) * num.signum();
    i64::try_from(rounded).unwrap_or(i64::MAX)
}

/// 預估還清的結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payoff {
    /// 餘額已 ≤ 0
    Cleared,
    /// 第 `months` 個月還清，即 `month`
    In { months: u32, month: Month },
    /// 每月應繳付不出利息
    Never,
    /// 超過模擬上限
    TooLong,
}

/// 從某月月底的餘額開始逐月模擬：每月先加利息再扣每月應繳，餘額 ≤ 0 的那個月還清。
/// 年利率未填視為 0。
pub fn payoff(balance: i64, from: Month, terms: DebtTerms) -> Option<Payoff> {
    let payment = terms.payment?;
    let rate = terms.rate.unwrap_or(0);
    if balance <= 0 {
        return Some(Payoff::Cleared);
    }
    let mut b = balance;
    let mut month = from;
    for months in 1..=PAYOFF_MAX_MONTHS {
        month = month.next();
        let interest = monthly_interest(b, rate);
        if payment <= interest {
            // 餘額只會越來越大（或不變），永遠還不完
            return Some(Payoff::Never);
        }
        b = b.saturating_add(interest) - payment;
        if b <= 0 {
            return Some(Payoff::In { months, month });
        }
    }
    Some(Payoff::TooLong)
}

impl Payoff {
    /// 顯示文字。
    pub fn describe(self) -> String {
        match self {
            Payoff::Cleared => "已還清".into(),
            Payoff::In { months, month } => {
                let (y, m) = (months / 12, months % 12);
                let span = match (y, m) {
                    (0, m) => format!("{m} 個月"),
                    (y, 0) => format!("{y} 年"),
                    (y, m) => format!("{y} 年 {m} 個月"),
                };
                format!("{month}（約 {span}）")
            }
            Payoff::Never => "以目前月付無法還清".into(),
            Payoff::TooLong => format!("超過 {} 年", PAYOFF_MAX_MONTHS / 12),
        }
    }
}

/// 某月的繳款日：該月沒有這一天時為月底。
pub fn due_date(month: Month, due_day: u32) -> u32 {
    due_day.min(month.days_in_month())
}

/// 下一個繳款日（今天或之後）與距今天數。`today` 為 (月份, 日)。
pub fn next_due(today: (Month, u32), due_day: u32) -> (Month, u32, u32) {
    let (month, day) = today;
    let this = due_date(month, due_day);
    if this >= day {
        (month, this, this - day)
    } else {
        let next = month.next();
        let d = due_date(next, due_day);
        (next, d, month.days_in_month() - day + d)
    }
}

/// 繳款提醒：下一個繳款日在 `REMIND_DAYS` 天內（含當天）時回傳 (日期 `YYYY-MM-DD`, 距今天數)。
pub fn upcoming_due(today: (Month, u32), due_day: u32) -> Option<(String, u32)> {
    let (month, day, days) = next_due(today, due_day);
    (days <= REMIND_DAYS).then(|| {
        (
            format!("{:04}-{:02}-{day:02}", month.year(), month.month()),
            days,
        )
    })
}

/// 繳款日顯示：`15` → `每月 15 日`；29 日以後註明月底。
pub fn describe_due_day(due_day: u32) -> String {
    if due_day >= 29 {
        format!("每月 {due_day} 日（該月沒有這一天則為月底）")
    } else {
        format!("每月 {due_day} 日")
    }
}

/// 一則繳款提醒。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueReminder {
    pub account_id: i64,
    pub name: String,
    /// 繳款日 `YYYY-MM-DD`
    pub date: String,
    /// 距今天數（0 = 今天）
    pub days: u32,
}

/// 未封存、有繳款日的債務帳戶中，繳款日在 `REMIND_DAYS` 天內（含當天）者；依日期、帳戶順序排列。
pub fn due_reminders(accounts: &[Account], today: (Month, u32)) -> Vec<DueReminder> {
    let mut out: Vec<DueReminder> = accounts
        .iter()
        .filter(|a| a.kind() == Kind::Liability && !a.is_closed())
        .filter_map(|a| {
            let (date, days) = upcoming_due(today, a.debt.due_day?)?;
            Some(DueReminder {
                account_id: a.id,
                name: a.name.clone(),
                date,
                days,
            })
        })
        .collect();
    out.sort_by_key(|r| r.days);
    out
}

/// 「今天」「明天」「N 天後」
pub fn describe_days(days: u32) -> String {
    match days {
        0 => "今天".into(),
        1 => "明天".into(),
        n => format!("{n} 天後"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    #[test]
    fn parses_rates() {
        assert_eq!(parse_rate("15"), Ok(Some(15_000)));
        assert_eq!(parse_rate(" 2.345% "), Ok(Some(2_345)));
        assert_eq!(parse_rate("２．５％"), Ok(Some(2_500)));
        assert_eq!(parse_rate("0"), Ok(Some(0)));
        assert_eq!(parse_rate("100"), Ok(Some(100_000)));
        assert_eq!(parse_rate(""), Ok(None));
        for bad in ["100.001", "1.2345", "-1", "abc", ".5", "1,5", "1000"] {
            assert!(parse_rate(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn formats_rates() {
        assert_eq!(format_rate(15_000), "15%");
        assert_eq!(format_rate(2_345), "2.345%");
        assert_eq!(format_rate(2_500), "2.5%");
        assert_eq!(format_rate(50), "0.05%");
        assert_eq!(format_rate(0), "0%");
    }

    #[test]
    fn validates_terms() {
        let mut e = FieldErrors::default();
        let t = validate(
            DebtInput {
                rate: "3.5",
                payment: "12,000",
                due_day: "15",
            },
            &mut e,
        );
        assert!(e.is_empty());
        assert_eq!(
            t,
            DebtTerms {
                rate: Some(3_500),
                payment: Some(12_000),
                due_day: Some(15)
            }
        );
        let mut e = FieldErrors::default();
        let t = validate(
            DebtInput {
                rate: "x",
                payment: "0",
                due_day: "32",
            },
            &mut e,
        );
        assert!(t.is_empty());
        assert!(e.get("rate").is_some() && e.get("payment").is_some());
        assert_eq!(e.get("due_day"), Some("繳款日請輸入 1～31"));
        let mut e = FieldErrors::default();
        assert!(validate(DebtInput::default(), &mut e).is_empty() && e.is_empty());
    }

    #[test]
    fn interest_rounds_once() {
        // 100,000 × 15% ÷ 12 = 1,250
        assert_eq!(monthly_interest(100_000, 15_000), 1_250);
        // 10,000 × 3% ÷ 12 = 25
        assert_eq!(monthly_interest(10_000, 3_000), 25);
        // 1,000 × 1% ÷ 12 = 0.833… → 1
        assert_eq!(monthly_interest(1_000, 1_000), 1);
        // 600 × 1% ÷ 12 = 0.5 → 1（遠離 0）
        assert_eq!(monthly_interest(600, 1_000), 1);
        assert_eq!(monthly_interest(599, 1_000), 0);
        assert_eq!(monthly_interest(-1_200, 1_000), -1);
    }

    #[test]
    fn simulates_payoff() {
        let terms = |rate, payment| DebtTerms {
            rate,
            payment,
            due_day: None,
        };
        // 無利率：30,000 每月 10,000 → 3 個月
        assert_eq!(
            payoff(30_000, m("2026-12"), terms(None, Some(10_000))),
            Some(Payoff::In {
                months: 3,
                month: m("2027-03")
            })
        );
        // 有利率多一個月：100,000、12%、每月 10,000
        // 每月約 1% 利息，第 10 個月後剩 5,840，第 11 個月還清
        let p = payoff(100_000, m("2026-12"), terms(Some(12_000), Some(10_000))).unwrap();
        assert_eq!(
            p,
            Payoff::In {
                months: 11,
                month: m("2027-11")
            }
        );
        assert_eq!(p.describe(), "2027-11（約 11 個月）");
        // 付不出利息
        assert_eq!(
            payoff(1_200_000, m("2026-12"), terms(Some(12_000), Some(12_000))),
            Some(Payoff::Never)
        );
        assert_eq!(Payoff::Never.describe(), "以目前月付無法還清");
        assert_eq!(
            payoff(0, m("2026-12"), terms(None, Some(1))),
            Some(Payoff::Cleared)
        );
        assert_eq!(payoff(1_000, m("2026-12"), terms(Some(1_000), None)), None);
        assert_eq!(
            payoff(1_000_000, m("2026-12"), terms(None, Some(1))),
            Some(Payoff::TooLong)
        );
        let p = payoff(260_000, m("2026-12"), terms(None, Some(10_000))).unwrap();
        assert_eq!(p.describe(), "2029-02（約 2 年 2 個月）");
        let p = payoff(240_000, m("2026-12"), terms(None, Some(10_000))).unwrap();
        assert_eq!(p.describe(), "2028-12（約 2 年）");
    }

    #[test]
    fn due_dates_clamp_to_month_end() {
        assert_eq!(due_date(m("2027-02"), 31), 28);
        assert_eq!(due_date(m("2028-02"), 30), 29);
        assert_eq!(due_date(m("2026-12"), 15), 15);
        assert_eq!(next_due((m("2026-12"), 11), 15), (m("2026-12"), 15, 4));
        assert_eq!(next_due((m("2026-12"), 15), 15), (m("2026-12"), 15, 0));
        assert_eq!(next_due((m("2026-12"), 30), 2), (m("2027-01"), 2, 3));
        // 1 月 31 日、繳款日 30：下一次是 2 月底
        assert_eq!(next_due((m("2027-01"), 31), 30), (m("2027-02"), 28, 28));
        // 2 月 28 日、繳款日 31：今天就是（月底）
        assert_eq!(next_due((m("2027-02"), 28), 31), (m("2027-02"), 28, 0));
    }

    #[test]
    fn reminds_within_three_days() {
        assert_eq!(
            upcoming_due((m("2026-12"), 12), 15),
            Some(("2026-12-15".into(), 3))
        );
        assert_eq!(upcoming_due((m("2026-12"), 11), 15), None);
        assert_eq!(
            upcoming_due((m("2026-12"), 31), 1),
            Some(("2027-01-01".into(), 1))
        );
        assert_eq!(upcoming_due((m("2026-12"), 16), 15), None);
        assert_eq!(describe_days(0), "今天");
        assert_eq!(describe_days(1), "明天");
        assert_eq!(describe_days(3), "3 天後");
    }

    #[test]
    fn reminders_skip_closed_and_assets() {
        use crate::domain::account::Category;
        let account = |id, category, due_day, closed: Option<&str>| Account {
            id,
            name: format!("帳戶{id}"),
            category,
            institution: None,
            opened: m("2026-01"),
            closed: closed.map(m),
            sort_order: 0,
            symbol: None,
            debt: DebtTerms {
                due_day,
                ..DebtTerms::default()
            },
        };
        let accounts = [
            account(1, Category::ShortTermDebt, Some(15), None),
            account(2, Category::ShortTermDebt, Some(12), None),
            account(3, Category::ShortTermDebt, Some(13), Some("2026-12")),
            account(4, Category::LongTermDebt, None, None),
            account(5, Category::LongTermDebt, Some(20), None),
        ];
        let r = due_reminders(&accounts, (m("2026-12"), 12));
        assert_eq!(
            r.iter().map(|r| (r.account_id, r.days)).collect::<Vec<_>>(),
            [(2, 0), (1, 3)]
        );
        assert_eq!(r[1].date, "2026-12-15");
    }
}
