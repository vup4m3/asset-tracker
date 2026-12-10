use std::fmt;

/// 一個日曆月份（例：2026-03）。快照、開立月份、封存月份都以它表示。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month {
    // 欄位順序決定 Ord：先比年再比月
    year: i32,
    month: u32,
}

/// 台灣時區（UTC+8，無日光節約）。
pub const TAIPEI_UTC_OFFSET_SECS: i64 = 8 * 3600;

impl Month {
    pub fn new(year: i32, month: u32) -> Option<Self> {
        ((1000..=9999).contains(&year) && (1..=12).contains(&month)).then_some(Self { year, month })
    }

    pub fn year(self) -> i32 {
        self.year
    }

    pub fn month(self) -> u32 {
        self.month
    }

    /// 解析 `YYYY-MM`（`<input type="month">` 的格式）。
    pub fn parse(s: &str) -> Option<Self> {
        let (y, m) = s.trim().split_once('-')?;
        if y.len() != 4 || m.len() != 2 {
            return None;
        }
        Self::new(y.parse().ok()?, m.parse().ok()?)
    }

    /// 由 `YYYY-MM-DD` 取出月份（不檢查日）。
    pub fn from_date(s: &str) -> Option<Self> {
        let (ym, d) = s.rsplit_once('-')?;
        if d.len() != 2 || !d.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Self::parse(ym)
    }

    /// 由 Unix 秒數與時區位移算出當地月份。
    pub fn from_unix_secs(secs: i64, utc_offset_secs: i64) -> Self {
        let days = (secs + utc_offset_secs).div_euclid(86_400);
        let (year, month, _) = civil_from_days(days);
        Self { year, month }
    }

    pub fn days_in_month(self) -> u32 {
        match self.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            _ if is_leap_year(self.year) => 29,
            _ => 28,
        }
    }

    /// 月初 `YYYY-MM-01`：開立月份、封存月份的儲存格式。
    pub fn first_day(self) -> String {
        format!("{self}-01")
    }

    /// 月底 `YYYY-MM-DD`：快照日期的儲存格式。
    pub fn last_day(self) -> String {
        format!("{self}-{:02}", self.days_in_month())
    }

    pub fn next(self) -> Self {
        if self.month == 12 {
            Self {
                year: self.year + 1,
                month: 1,
            }
        } else {
            Self {
                year: self.year,
                month: self.month + 1,
            }
        }
    }

    pub fn prev(self) -> Self {
        if self.month == 1 {
            Self {
                year: self.year - 1,
                month: 12,
            }
        } else {
            Self {
                year: self.year,
                month: self.month - 1,
            }
        }
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// 1970-01-01 起算的天數 → (年, 月, 日)。Howard Hinnant 的 civil_from_days。
pub(crate) fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y as i32, m as u32, d as u32)
}

/// (年, 月, 日) → 1970-01-01 起算的天數。Howard Hinnant 的 days_from_civil（`civil_from_days` 的反函數）。
#[cfg(test)]
pub(crate) fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(m);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    #[test]
    fn days_from_civil_inverts_civil_from_days() {
        for z in [-1, 0, 59, 20_797, 20_819, 21_000, 30_000] {
            let (y, mo, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, mo, d), z);
        }
    }

    #[test]
    fn parse_and_display() {
        assert_eq!(m("2026-03").to_string(), "2026-03");
        assert_eq!(Month::parse(" 2026-12 "), Month::new(2026, 12));
        for bad in [
            "2026-13", "2026-00", "2026-3", "26-03", "2026/03", "", "abcd-ef",
        ] {
            assert_eq!(Month::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn from_date() {
        assert_eq!(Month::from_date("2026-05-01"), Some(m("2026-05")));
        assert_eq!(Month::from_date("2026-05-31"), Some(m("2026-05")));
        assert_eq!(Month::from_date("2026-05"), None);
    }

    #[test]
    fn first_and_last_day() {
        assert_eq!(m("2026-05").first_day(), "2026-05-01");
        assert_eq!(m("2026-03").last_day(), "2026-03-31");
        assert_eq!(m("2026-04").last_day(), "2026-04-30");
        assert_eq!(m("2026-02").last_day(), "2026-02-28");
        assert_eq!(m("2028-02").last_day(), "2028-02-29");
        assert_eq!(m("2100-02").last_day(), "2100-02-28");
        assert_eq!(m("2000-02").last_day(), "2000-02-29");
    }

    #[test]
    fn next_prev_and_order() {
        assert_eq!(m("2026-12").next(), m("2027-01"));
        assert_eq!(m("2027-01").prev(), m("2026-12"));
        assert_eq!(m("2026-05").next(), m("2026-06"));
        assert!(m("2026-12") < m("2027-01"));
        assert!(m("2026-04") < m("2026-05"));
    }

    #[test]
    fn from_unix_secs_uses_offset() {
        // 2026-11-30T16:00:00Z = 台北 2026-12-01 00:00
        let secs = 1_796_054_400;
        assert_eq!(Month::from_unix_secs(secs, 0), m("2026-11"));
        assert_eq!(
            Month::from_unix_secs(secs, TAIPEI_UTC_OFFSET_SECS),
            m("2026-12")
        );
        assert_eq!(Month::from_unix_secs(0, 0), m("1970-01"));
    }
}
