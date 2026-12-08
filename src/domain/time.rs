//! 當地時間（固定時區位移）的格式化，用於匯出檔名與備份檔名。

use super::month::civil_from_days;

/// 某個時間點在固定時區下的日期與時間。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    utc_offset_secs: i64,
}

impl LocalDateTime {
    pub fn from_unix_secs(secs: i64, utc_offset_secs: i64) -> Self {
        let local = secs + utc_offset_secs;
        let (year, month, day) = civil_from_days(local.div_euclid(86_400));
        let s = local.rem_euclid(86_400);
        Self {
            year,
            month,
            day,
            hour: (s / 3600) as u32,
            minute: (s % 3600 / 60) as u32,
            second: (s % 60) as u32,
            utc_offset_secs,
        }
    }

    /// `20261208`
    pub fn compact_date(&self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }

    /// `20261208-153000`
    pub fn compact(&self) -> String {
        format!(
            "{}-{:02}{:02}{:02}",
            self.compact_date(),
            self.hour,
            self.minute,
            self.second
        )
    }

    /// `2026-12-08T15:30:00+08:00`
    pub fn iso8601(&self) -> String {
        let sign = if self.utc_offset_secs < 0 { '-' } else { '+' };
        let off = self.utc_offset_secs.unsigned_abs();
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            off / 3600,
            off % 3600 / 60
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::month::TAIPEI_UTC_OFFSET_SECS;

    #[test]
    fn formats_taipei_time() {
        // 2026-12-08T07:30:05Z = 台北 15:30:05
        let t = LocalDateTime::from_unix_secs(1_796_715_005, TAIPEI_UTC_OFFSET_SECS);
        assert_eq!(t.compact_date(), "20261208");
        assert_eq!(t.compact(), "20261208-153005");
        assert_eq!(t.iso8601(), "2026-12-08T15:30:05+08:00");
    }

    #[test]
    fn crosses_midnight() {
        // 2026-12-31T16:00:00Z = 台北 2027-01-01 00:00
        let t = LocalDateTime::from_unix_secs(1_798_732_800, TAIPEI_UTC_OFFSET_SECS);
        assert_eq!(t.compact(), "20270101-000000");
    }
}
