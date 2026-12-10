//! 推播提醒：什麼時候該送哪些通知（純邏輯，送出與防重複在 `notify` 與 `db::notifications`）。
//!
//! - 繳款提醒：繳款日前 3 天當天（台北時間 09:00 起），每個帳戶每個繳款日一次。
//! - 快照提醒：每月最後一天 20:00 起，本月仍沒有快照時，每月一次。
//!
//! 送出失敗時下個整點重試；條件只在當天成立，所以當天沒送成就放棄。

use super::account::{Account, Kind};
use super::debt::{next_due, REMIND_DAYS};
use super::month::Month;
use super::time::LocalDateTime;

/// 繳款提醒從幾點開始送（避免半夜推播）。
pub const DUE_HOUR: u32 = 9;
/// 快照提醒的時間。
pub const SNAPSHOT_HOUR: u32 = 20;

/// 一則要送出的通知；(`kind`, `target`, `date`) 唯一，用來防重複。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// `due` 或 `snapshot`
    pub kind: &'static str,
    /// 繳款提醒為帳戶 id，快照提醒為月份
    pub target: String,
    /// 通知所屬的日期 `YYYY-MM-DD`：繳款日，或月底
    pub date: String,
    pub title: String,
    pub body: String,
}

/// 現在該送的通知（尚未扣除已送過的）。
pub fn pending(now: LocalDateTime, accounts: &[Account], has_snapshot: bool) -> Vec<Notification> {
    let Some(month) = Month::new(now.year, now.month) else {
        return Vec::new();
    };
    let today = (month, now.day);
    let mut out = Vec::new();

    if now.hour >= DUE_HOUR {
        for a in accounts
            .iter()
            .filter(|a| a.kind() == Kind::Liability && !a.is_closed())
        {
            let Some(due_day) = a.debt.due_day else {
                continue;
            };
            let (m, day, days) = next_due(today, due_day);
            if days != REMIND_DAYS {
                continue;
            }
            let date = format!("{:04}-{:02}-{day:02}", m.year(), m.month());
            out.push(Notification {
                kind: "due",
                target: a.id.to_string(),
                body: format!("{} 的繳款日是 {date}（{REMIND_DAYS} 天後）。", a.name),
                title: format!("繳款提醒：{}", a.name),
                date,
            });
        }
    }

    if now.day == month.days_in_month() && now.hour >= SNAPSHOT_HOUR && !has_snapshot {
        out.push(Notification {
            kind: "snapshot",
            target: month.to_string(),
            date: month.last_day(),
            title: format!("{month} 還沒有快照"),
            body: format!("今天是 {month} 的最後一天，記得新增本月快照。"),
        });
    }
    out
}

/// HTTP 標頭用的 RFC 2047 編碼（`=?UTF-8?B?…?=`），讓中文標題可以放進 `Title` 標頭；純 ASCII 原樣傳回。
pub fn header_value(text: &str) -> String {
    if text.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        return text.to_string();
    }
    format!("=?UTF-8?B?{}?=", base64(text.as_bytes()))
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account::Category;
    use crate::domain::debt::DebtTerms;

    fn at(year: i32, month: u32, day: u32, hour: u32) -> LocalDateTime {
        // 由台北時間反推 Unix 秒，避免手寫 struct（欄位不公開）
        let m = Month::new(year, month).unwrap();
        let days = crate::domain::month::days_from_civil(m.year(), m.month(), day);
        LocalDateTime::from_unix_secs(days * 86_400 + i64::from(hour) * 3600 - 8 * 3600, 8 * 3600)
    }

    fn debt(id: i64, due_day: Option<u32>, closed: Option<&str>) -> Account {
        Account {
            id,
            name: format!("卡{id}"),
            category: Category::ShortTermDebt,
            institution: None,
            opened: Month::parse("2026-01").unwrap(),
            closed: closed.map(|c| Month::parse(c).unwrap()),
            sort_order: 0,
            symbol: None,
            debt: DebtTerms {
                due_day,
                ..DebtTerms::default()
            },
        }
    }

    #[test]
    fn due_reminder_three_days_before_from_nine() {
        let accounts = [
            debt(1, Some(15), None),
            debt(2, Some(14), None),
            debt(3, Some(15), Some("2026-12")),
            debt(4, None, None),
        ];
        assert!(pending(at(2026, 12, 12, 8), &accounts, true).is_empty());
        let n = pending(at(2026, 12, 12, 9), &accounts, true);
        assert_eq!(
            n,
            [Notification {
                kind: "due",
                target: "1".into(),
                date: "2026-12-15".into(),
                title: "繳款提醒：卡1".into(),
                body: "卡1 的繳款日是 2026-12-15（3 天後）。".into(),
            }]
        );
        // 跨月：12/29 → 1/1
        let n = pending(at(2026, 12, 29, 10), &[debt(1, Some(1), None)], true);
        assert_eq!(n[0].date, "2027-01-01");
        // 繳款日 31、2 月底
        let n = pending(at(2027, 2, 25, 10), &[debt(1, Some(31), None)], true);
        assert_eq!(n[0].date, "2027-02-28");
    }

    #[test]
    fn snapshot_reminder_on_last_day_from_eight_pm() {
        assert!(pending(at(2026, 12, 31, 19), &[], false).is_empty());
        assert!(pending(at(2026, 12, 30, 21), &[], false).is_empty());
        assert!(pending(at(2026, 12, 31, 20), &[], true).is_empty());
        let n = pending(at(2026, 12, 31, 20), &[], false);
        assert_eq!(n.len(), 1);
        assert_eq!(
            (n[0].kind, n[0].target.as_str(), n[0].date.as_str()),
            ("snapshot", "2026-12", "2026-12-31")
        );
        assert_eq!(n[0].title, "2026-12 還沒有快照");
        assert_eq!(
            pending(at(2027, 2, 28, 23), &[], false)[0].date,
            "2027-02-28"
        );
    }

    #[test]
    fn encodes_headers() {
        assert_eq!(header_value("hello"), "hello");
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(header_value("繳款"), "=?UTF-8?B?57mz5qy+?=");
    }
}
