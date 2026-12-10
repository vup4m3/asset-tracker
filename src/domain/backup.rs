//! 完整備份（JSON）：格式、由資料建立、驗證後匯回。
//!
//! 帳戶以名稱對應（名稱唯一）；種類由分類決定，不另外儲存。
//! 匯入時套用與網頁輸入相同的規則，任何一項不合格就整批拒絕。
//!
//! 版本 2 加入標的與持股；版本 1（沒有標的、沒有持股）仍可匯入。收盤價不在備份中。

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::account::{Account, Category, Kind};
use super::debt::{self, rate_number, DebtInput, DebtTerms};
use super::form::FieldErrors;
use super::holding::{parse_symbol, Holding};
use super::money::AMOUNT_LIMIT;
use super::month::Month;
use super::snapshot::NOTE_MAX_CHARS;
use super::summary::Summary;

pub const FORMAT: &str = "asset-tracker";
pub const VERSION: u32 = 2;
/// 可匯入的版本。
const SUPPORTED: [u32; 2] = [1, 2];

const NAME_MAX_CHARS: usize = 50;
const INSTITUTION_MAX_CHARS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub exported_at: String,
    pub accounts: Vec<BackupAccount>,
    pub snapshots: Vec<BackupSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupAccount {
    pub name: String,
    /// 分類名稱，例：存款
    pub category: String,
    #[serde(default)]
    pub institution: Option<String>,
    /// 開立月份 `YYYY-MM`
    pub opened: String,
    /// 封存月份 `YYYY-MM`；未封存為 null
    #[serde(default)]
    pub closed: Option<String>,
    #[serde(default)]
    pub sort_order: i64,
    /// 標的代號；沒有為 null（版本 2）
    #[serde(default)]
    pub symbol: Option<String>,
    /// 債務帳戶的年利率（%，字串，例："2.345"）；沒有則省略（版本 2）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interest_rate: Option<String>,
    /// 債務帳戶的每月應繳（元）（版本 2）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_payment: Option<i64>,
    /// 債務帳戶的繳款日 1～31（版本 2）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_day: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupSnapshot {
    /// `YYYY-MM`
    pub month: String,
    #[serde(default)]
    pub note: Option<String>,
    pub entries: Vec<BackupEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupEntry {
    pub account: String,
    pub amount: i64,
    /// 持股的股數與投入成本，兩者一起出現（版本 2）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<i64>,
}

/// 建立備份用的一張快照（帳戶以 id 表示）。
pub struct SnapshotData {
    pub month: Month,
    pub note: Option<String>,
    pub entries: Vec<(i64, i64)>,
    /// 帳戶 id → 持股
    pub holdings: HashMap<i64, Holding>,
}

impl Backup {
    /// 由目前的帳戶與快照建立備份。快照依月份、金額依帳戶顯示順序排列。
    pub fn from_data(
        accounts: &[Account],
        snapshots: &[SnapshotData],
        exported_at: String,
    ) -> Self {
        let mut ordered: Vec<&Account> = accounts.iter().collect();
        ordered.sort_by_key(|a| (a.category.index(), a.sort_order, a.id));
        let rank: HashMap<i64, usize> =
            ordered.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
        let names: HashMap<i64, &str> = accounts.iter().map(|a| (a.id, a.name.as_str())).collect();

        let mut snaps: Vec<&SnapshotData> = snapshots.iter().collect();
        snaps.sort_by_key(|s| s.month);

        Backup {
            format: FORMAT.to_string(),
            version: VERSION,
            exported_at,
            accounts: ordered
                .iter()
                .map(|a| BackupAccount {
                    name: a.name.clone(),
                    category: a.category.as_str().to_string(),
                    institution: a.institution.clone(),
                    opened: a.opened.to_string(),
                    closed: a.closed.map(|c| c.to_string()),
                    sort_order: a.sort_order,
                    symbol: a.symbol.clone(),
                    interest_rate: a.debt.rate.map(rate_number),
                    monthly_payment: a.debt.payment,
                    due_day: a.debt.due_day,
                })
                .collect(),
            snapshots: snaps
                .iter()
                .map(|s| {
                    let mut entries: Vec<(i64, i64)> = s.entries.clone();
                    entries.sort_by_key(|(id, _)| rank.get(id).copied().unwrap_or(usize::MAX));
                    BackupSnapshot {
                        month: s.month.to_string(),
                        note: s.note.clone(),
                        entries: entries
                            .into_iter()
                            .filter_map(|(id, amount)| {
                                let holding = s.holdings.get(&id);
                                names.get(&id).map(|n| BackupEntry {
                                    account: n.to_string(),
                                    amount,
                                    quantity: holding.map(|h| h.quantity),
                                    cost: holding.map(|h| h.cost),
                                })
                            })
                            .collect(),
                    }
                })
                .collect(),
        }
    }
}

/// 驗證通過、可寫入資料庫的帳戶。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidAccount {
    pub name: String,
    pub category: Category,
    pub institution: Option<String>,
    pub opened: Month,
    pub closed: Option<Month>,
    pub sort_order: i64,
    pub symbol: Option<String>,
    pub debt: DebtTerms,
}

/// 驗證通過、可寫入資料庫的快照；金額與持股以帳戶在 `accounts` 中的索引表示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidSnapshot {
    pub month: Month,
    pub note: Option<String>,
    pub entries: Vec<(usize, i64)>,
    pub holdings: Vec<(usize, Holding)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidBackup {
    pub accounts: Vec<ValidAccount>,
    pub snapshots: Vec<ValidSnapshot>,
}

impl ValidBackup {
    /// 預覽用：每張快照的彙總，依月份排序。
    pub fn summaries(&self) -> Vec<(Month, Summary)> {
        self.snapshots
            .iter()
            .map(|s| {
                let entries = s
                    .entries
                    .iter()
                    .map(|&(i, amount)| (self.accounts[i].category, amount));
                (s.month, Summary::from_entries(entries))
            })
            .collect()
    }
}

/// 解析並驗證備份 JSON。`current` 為本月（快照不得晚於本月）。
/// 錯誤以使用者看得懂的訊息列出，最多 20 則。
pub fn parse(json: &str, current: Month) -> Result<ValidBackup, Vec<String>> {
    let backup: Backup =
        serde_json::from_str(json).map_err(|e| vec![format!("不是有效的備份檔：{e}")])?;
    validate(&backup, current)
}

pub fn validate(backup: &Backup, current: Month) -> Result<ValidBackup, Vec<String>> {
    let mut errors = Vec::new();
    if backup.format != FORMAT {
        return Err(vec![format!(
            "不是 asset-tracker 的備份檔（format = {:?}）",
            backup.format
        )]);
    }
    if !SUPPORTED.contains(&backup.version) {
        return Err(vec![format!(
            "不支援的備份版本 {}（目前支援 1、{VERSION}）",
            backup.version
        )]);
    }

    let mut accounts = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for a in &backup.accounts {
        let label = format!("帳戶「{}」", a.name);
        let name = a.name.trim();
        if name.is_empty() {
            errors.push("有帳戶沒有名稱".to_string());
            continue;
        }
        if name != a.name {
            errors.push(format!("{label}的名稱前後有空白"));
        }
        if name.chars().count() > NAME_MAX_CHARS {
            errors.push(format!("{label}的名稱超過 {NAME_MAX_CHARS} 個字"));
        }
        if index.contains_key(name) {
            errors.push(format!("{label}重複"));
            continue;
        }
        let category = Category::parse(&a.category);
        if category.is_none() {
            errors.push(format!("{label}的分類「{}」不存在", a.category));
        }
        let institution = a
            .institution
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if institution.is_some_and(|i| i.chars().count() > INSTITUTION_MAX_CHARS) {
            errors.push(format!("{label}的機構超過 {INSTITUTION_MAX_CHARS} 個字"));
        }
        let opened = Month::parse(&a.opened);
        if opened.is_none() {
            errors.push(format!("{label}的開立月份「{}」格式錯誤", a.opened));
        }
        let closed = match &a.closed {
            None => None,
            Some(c) => match Month::parse(c) {
                Some(m) => Some(m),
                None => {
                    errors.push(format!("{label}的封存月份「{c}」格式錯誤"));
                    None
                }
            },
        };
        if let (Some(o), Some(c)) = (opened, closed) {
            if c <= o {
                errors.push(format!("{label}的封存月份 {c} 必須晚於開立月份 {o}"));
            }
        }
        let symbol = match (category, a.symbol.as_deref()) {
            (Some(c), Some(raw)) => parse_symbol(c, raw).unwrap_or_else(|e| {
                errors.push(format!("{label}的標的「{raw}」不合法：{e}"));
                None
            }),
            _ => None,
        };
        let debt = backup_debt(a, category, &label, &mut errors);
        if let (Some(category), Some(opened)) = (category, opened) {
            index.insert(name, accounts.len());
            accounts.push(ValidAccount {
                name: name.to_string(),
                category,
                institution: institution.map(str::to_string),
                opened,
                closed,
                sort_order: a.sort_order,
                symbol,
                debt,
            });
        }
    }

    let mut snapshots = Vec::new();
    let mut months = HashSet::new();
    for s in &backup.snapshots {
        let Some(month) = Month::parse(&s.month) else {
            errors.push(format!("快照月份「{}」格式錯誤", s.month));
            continue;
        };
        let label = format!("{month} 的快照");
        if !months.insert(month) {
            errors.push(format!("{label}重複"));
            continue;
        }
        if month > current {
            errors.push(format!("{label}在未來（本月為 {current}）"));
        }
        let note = s.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
        if note.is_some_and(|n| n.chars().count() > NOTE_MAX_CHARS) {
            errors.push(format!("{label}的備註超過 {NOTE_MAX_CHARS} 個字"));
        }
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        let mut holdings = Vec::new();
        for e in &s.entries {
            let Some(&i) = index.get(e.account.as_str()) else {
                errors.push(format!("{label}有不存在的帳戶「{}」", e.account));
                continue;
            };
            if !seen.insert(i) {
                errors.push(format!("{label}中「{}」出現兩次", e.account));
                continue;
            }
            if e.amount.abs() > AMOUNT_LIMIT {
                errors.push(format!("{label}中「{}」的金額超過上限", e.account));
            }
            let a = &accounts[i];
            if month < a.opened || a.closed.is_some_and(|c| month >= c) {
                errors.push(format!(
                    "{label}有「{}」的金額，但該帳戶在 {month} 不存續（開立 {}{}）",
                    a.name,
                    a.opened,
                    a.closed.map(|c| format!("、封存 {c}")).unwrap_or_default()
                ));
            }
            entries.push((i, e.amount));
            match (e.quantity, e.cost) {
                (None, None) => {}
                (Some(quantity), Some(cost)) => {
                    if a.symbol.is_none() {
                        errors.push(format!("{label}中「{}」沒有標的，不能有持股", a.name));
                    } else if quantity < 0 || cost < 0 {
                        errors.push(format!("{label}中「{}」的數量或投入成本為負數", a.name));
                    } else if quantity > AMOUNT_LIMIT || cost > AMOUNT_LIMIT {
                        errors.push(format!("{label}中「{}」的數量或投入成本超過上限", a.name));
                    } else {
                        holdings.push((i, Holding { quantity, cost }));
                    }
                }
                _ => errors.push(format!("{label}中「{}」的數量與投入成本要一起填", a.name)),
            }
        }
        snapshots.push(ValidSnapshot {
            month,
            note: note.map(str::to_string),
            entries,
            holdings,
        });
    }
    snapshots.sort_by_key(|s| s.month);

    if errors.is_empty() {
        Ok(ValidBackup {
            accounts,
            snapshots,
        })
    } else {
        errors.truncate(20);
        Err(errors)
    }
}

/// 還款條件：驗證規則與網頁輸入相同；只有債務帳戶可以有。
fn backup_debt(
    a: &BackupAccount,
    category: Option<Category>,
    label: &str,
    errors: &mut Vec<String>,
) -> DebtTerms {
    if a.interest_rate.is_none() && a.monthly_payment.is_none() && a.due_day.is_none() {
        return DebtTerms::default();
    }
    if category.is_some_and(|c| c.kind() != Kind::Liability) {
        errors.push(format!(
            "{label}不是債務帳戶，不能有年利率、每月應繳或繳款日"
        ));
        return DebtTerms::default();
    }
    let payment = a.monthly_payment.map(|p| p.to_string()).unwrap_or_default();
    let due_day = a.due_day.map(|d| d.to_string()).unwrap_or_default();
    let mut field_errors = FieldErrors::default();
    let terms = debt::validate(
        DebtInput {
            rate: a.interest_rate.as_deref().unwrap_or(""),
            payment: &payment,
            due_day: &due_day,
        },
        &mut field_errors,
    );
    for field in ["rate", "payment", "due_day"] {
        if let Some(e) = field_errors.get(field) {
            errors.push(format!("{label}：{e}"));
        }
    }
    terms
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    fn account(
        id: i64,
        name: &str,
        category: Category,
        sort_order: i64,
        closed: Option<&str>,
    ) -> Account {
        Account {
            id,
            name: name.into(),
            category,
            institution: None,
            opened: m("2026-03"),
            closed: closed.map(m),
            sort_order,
            symbol: None,
            debt: Default::default(),
        }
    }

    fn sample() -> Backup {
        let accounts = [
            account(1, "信用貸款", Category::LongTermDebt, 0, None),
            account(2, "甲銀行活存", Category::Deposit, 0, None),
            Account {
                symbol: Some("00679B".into()),
                ..account(3, "短債基金A", Category::Investment, 0, Some("2026-05"))
            },
        ];
        let snapshots = [
            SnapshotData {
                month: m("2026-04"),
                note: Some("月底".into()),
                entries: vec![(1, 500), (3, 200), (2, 1_000)],
                holdings: HashMap::from([(
                    3,
                    Holding {
                        quantity: 10,
                        cost: 180,
                    },
                )]),
            },
            SnapshotData {
                month: m("2026-03"),
                note: None,
                entries: vec![(2, 900), (1, 600)],
                holdings: HashMap::new(),
            },
        ];
        Backup::from_data(&accounts, &snapshots, "2026-12-08T15:30:00+08:00".into())
    }

    #[test]
    fn from_data_orders_and_names() {
        let b = sample();
        let names: Vec<&str> = b.accounts.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["甲銀行活存", "短債基金A", "信用貸款"]);
        assert_eq!(b.accounts[1].closed.as_deref(), Some("2026-05"));
        assert_eq!(b.snapshots[0].month, "2026-03");
        let april: Vec<&str> = b.snapshots[1]
            .entries
            .iter()
            .map(|e| e.account.as_str())
            .collect();
        assert_eq!(april, ["甲銀行活存", "短債基金A", "信用貸款"]);
    }

    #[test]
    fn json_round_trip_validates() {
        let b = sample();
        let json = serde_json::to_string_pretty(&b).unwrap();
        let v = parse(&json, m("2026-12")).unwrap();
        assert_eq!(v.accounts.len(), 3);
        assert_eq!(v.accounts[1].closed, Some(m("2026-05")));
        let summaries = v.summaries();
        assert_eq!(summaries[1].0, m("2026-04"));
        assert_eq!(summaries[1].1.assets(), 1_200);
        assert_eq!(summaries[1].1.liabilities(), 500);
        assert_eq!(v.accounts[1].symbol.as_deref(), Some("00679B"));
        assert_eq!(
            v.snapshots[1].holdings,
            [(
                1,
                Holding {
                    quantity: 10,
                    cost: 180
                }
            )]
        );
        // 沒有持股的金額不輸出持股欄位
        assert!(!json.contains("\"quantity\": null"));
    }

    #[test]
    fn accepts_version_1() {
        let json = r#"{"format":"asset-tracker","version":1,"accounts":[
            {"name":"活存","category":"存款","opened":"2026-03"}],
            "snapshots":[{"month":"2026-03","entries":[{"account":"活存","amount":5}]}]}"#;
        let v = parse(json, m("2026-12")).unwrap();
        assert_eq!(v.accounts[0].symbol, None);
        assert!(v.snapshots[0].holdings.is_empty());
    }

    #[test]
    fn rejects_bad_holdings() {
        let e = errors_of(|b| b.accounts[1].symbol = Some("台積電".into()));
        assert!(
            e.iter().any(|x| x.contains("標的「台積電」不合法")),
            "{e:?}"
        );
        let e = errors_of(|b| b.accounts[0].symbol = Some("0050".into()));
        assert!(e.iter().any(|x| x.contains("不能設定標的")), "{e:?}");
        // 4 月快照的第 2 筆是短債基金A（有標的）
        let e = errors_of(|b| b.snapshots[1].entries[1].cost = None);
        assert!(e.iter().any(|x| x.contains("要一起填")), "{e:?}");
        let e = errors_of(|b| b.snapshots[1].entries[1].quantity = Some(-1));
        assert!(e.iter().any(|x| x.contains("負數")), "{e:?}");
        let e = errors_of(|b| {
            b.snapshots[1].entries[0].quantity = Some(1);
            b.snapshots[1].entries[0].cost = Some(1);
        });
        assert!(e.iter().any(|x| x.contains("沒有標的")), "{e:?}");
    }

    fn errors_of(edit: impl FnOnce(&mut Backup)) -> Vec<String> {
        let mut b = sample();
        edit(&mut b);
        validate(&b, m("2026-12")).unwrap_err()
    }

    #[test]
    fn rejects_wrong_format_or_version() {
        assert!(errors_of(|b| b.format = "other".into())[0].contains("不是 asset-tracker"));
        assert!(errors_of(|b| b.version = 3)[0].contains("不支援的備份版本 3"));
        assert!(parse("{", m("2026-12")).unwrap_err()[0].contains("不是有效的備份檔"));
    }

    #[test]
    fn rejects_bad_accounts() {
        let e = errors_of(|b| b.accounts[0].name = "短債基金A".into());
        assert!(e.iter().any(|x| x.contains("重複")), "{e:?}");
        let e = errors_of(|b| b.accounts[0].category = "投資資產".into());
        assert!(
            e.iter().any(|x| x.contains("分類「投資資產」不存在")),
            "{e:?}"
        );
        let e = errors_of(|b| b.accounts[1].closed = Some("2026-03".into()));
        assert!(e.iter().any(|x| x.contains("必須晚於開立月份")), "{e:?}");
        let e = errors_of(|b| b.accounts[0].opened = "2026/03".into());
        assert!(
            e.iter().any(|x| x.contains("開立月份「2026/03」格式錯誤")),
            "{e:?}"
        );
    }

    #[test]
    fn rejects_bad_snapshots() {
        let e = errors_of(|b| b.snapshots[0].entries[0].account = "不存在".into());
        assert!(
            e.iter().any(|x| x.contains("不存在的帳戶「不存在」")),
            "{e:?}"
        );
        let e = errors_of(|b| b.snapshots[1].month = "2026-03".into());
        assert!(e.iter().any(|x| x.contains("重複")), "{e:?}");
        let e = errors_of(|b| b.snapshots[1].month = "2027-01".into());
        assert!(e.iter().any(|x| x.contains("在未來")), "{e:?}");
        // 短債基金A 封存於 2026-05，5 月不得有金額
        let e = errors_of(|b| b.snapshots[1].month = "2026-05".into());
        assert!(e.iter().any(|x| x.contains("不存續")), "{e:?}");
        let e = errors_of(|b| b.snapshots[0].entries[0].amount = AMOUNT_LIMIT + 1);
        assert!(e.iter().any(|x| x.contains("超過上限")), "{e:?}");
        let e = errors_of(|b| {
            let dup = b.snapshots[0].entries[0].clone();
            b.snapshots[0].entries.push(dup);
        });
        assert!(e.iter().any(|x| x.contains("出現兩次")), "{e:?}");
    }
}
