//! 快照：月份、表單列出的帳戶、上月快照、金額驗證。
//! 規則見 docs/adr/0001 與 CLAUDE.md「快照與存續規則」。

use std::collections::HashMap;

use super::account::Account;
use super::form::FieldErrors;
use super::holding::{parse_non_negative, Holding, Unit};
use super::money::parse_amount;
use super::month::Month;

pub const NOTE_MAX_CHARS: usize = 200;

/// 新增：每個帳戶都必須填；編輯：可留空（留空 = 未填）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    New,
    Edit,
}

/// 金額欄位的表單名稱。
pub fn field_name(account_id: i64) -> String {
    format!("amount-{account_id}")
}

/// 股數欄位的表單名稱。
pub fn quantity_field(account_id: i64) -> String {
    format!("quantity-{account_id}")
}

/// 投入成本欄位的表單名稱。
pub fn cost_field(account_id: i64) -> String {
    format!("cost-{account_id}")
}

/// 一個帳戶在表單中的欄位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryField {
    Amount,
    Quantity,
    Cost,
}

/// 解析表單欄位名稱：`amount-12` → (金額, 12)。
pub fn parse_field_name(key: &str) -> Option<(EntryField, i64)> {
    let (field, id) = key.split_once('-')?;
    let field = match field {
        "amount" => EntryField::Amount,
        "quantity" => EntryField::Quantity,
        "cost" => EntryField::Cost,
        _ => return None,
    };
    Some((field, id.parse().ok()?))
}

/// 一個帳戶在表單中的原始輸入（沒送出的欄位為空白）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntryInput {
    pub amount: String,
    pub quantity: String,
    pub cost: String,
}

impl EntryInput {
    pub fn set(&mut self, field: EntryField, value: String) {
        match field {
            EntryField::Amount => self.amount = value,
            EntryField::Quantity => self.quantity = value,
            EntryField::Cost => self.cost = value,
        }
    }
}

/// 快照月份：格式正確且不晚於本月。
pub fn validate_month(raw: &str, current: Month) -> Result<Month, String> {
    let month = Month::parse(raw).ok_or_else(|| "請選擇月份".to_string())?;
    if month > current {
        return Err(format!("不能建立未來月份的快照（本月為 {current}）"));
    }
    Ok(month)
}

/// 上月快照：早於 `target` 且最接近的快照月份（可跳月）。
pub fn reference_month(target: Month, months: &[Month]) -> Option<Month> {
    months.iter().copied().filter(|&m| m < target).max()
}

/// 下一張快照：晚於 `target` 且最接近的快照月份。
pub fn next_month(target: Month, months: &[Month]) -> Option<Month> {
    months.iter().copied().filter(|&m| m > target).min()
}

/// 未填：該月存續、但快照中沒有金額的帳戶；依分類、sort_order 排序。
pub fn unfilled_accounts<'a>(
    month: Month,
    accounts: &'a [Account],
    entries: &HashMap<i64, i64>,
) -> Vec<&'a Account> {
    form_accounts(month, accounts, |id| entries.contains_key(&id))
        .into_iter()
        .filter(|a| !entries.contains_key(&a.id))
        .collect()
}

/// 表單要列出的帳戶：該月存續者，加上快照中已有金額者；依分類、sort_order 排序。
pub fn form_accounts(
    month: Month,
    accounts: &[Account],
    has_entry: impl Fn(i64) -> bool,
) -> Vec<&Account> {
    let mut rows: Vec<&Account> = accounts
        .iter()
        .filter(|a| a.survives_in(month) || has_entry(a.id))
        .collect();
    rows.sort_by_key(|a| (a.category.index(), a.sort_order, a.id));
    rows
}

/// 驗證通過的快照內容；`amounts`、`holdings` 只含有填寫的帳戶。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapshotDraft {
    pub note: Option<String>,
    pub amounts: Vec<(i64, i64)>,
    /// 持股；每一筆的帳戶都在 `amounts` 中
    pub holdings: Vec<(i64, Holding)>,
}

/// 表單列出的一個帳戶。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormRow {
    pub id: i64,
    /// 有標的：要填持股，`Some` 為數量的單位
    pub unit: Option<Unit>,
}

/// 驗證表單送出的金額、持股與備註。`rows` 是表單列出的帳戶；
/// `inputs` 是帳戶 id → 原始輸入。
///
/// 持股（股數與投入成本）只對有標的的帳戶：兩格要一起填或一起留空，
/// 新增時必填；有持股就必須有金額。沒有標的的帳戶送出的持股欄位忽略。
pub fn validate_entries(
    mode: Mode,
    rows: &[FormRow],
    inputs: &HashMap<i64, EntryInput>,
    note: &str,
) -> Result<SnapshotDraft, FieldErrors> {
    let mut errors = FieldErrors::default();

    if inputs.keys().any(|id| !rows.iter().any(|r| r.id == *id)) {
        errors.add("form", "表單含有不屬於此快照的帳戶，請重新整理頁面後再試");
    }

    let empty = EntryInput::default();
    let mut amounts = Vec::new();
    let mut holdings = Vec::new();
    for row in rows {
        let id = row.id;
        let input = inputs.get(&id).unwrap_or(&empty);
        let amount = match parse_amount(&input.amount) {
            Ok(Some(v)) => {
                amounts.push((id, v));
                Some(v)
            }
            Ok(None) if mode == Mode::New => {
                errors.add(field_name(id), "請填寫金額（可填 0）");
                None
            }
            Ok(None) => None,
            Err(e) => {
                errors.add(field_name(id), e);
                None
            }
        };
        let Some(unit) = row.unit else {
            continue;
        };

        let mut parse =
            |field: String, raw: &str| parse_non_negative(raw).map_err(|e| errors.add(field, e));
        let quantity = parse(quantity_field(id), &input.quantity);
        let cost = parse(cost_field(id), &input.cost);
        match (quantity, cost) {
            (Ok(Some(quantity)), Ok(Some(cost))) => {
                if amount.is_none() && parse_amount(&input.amount).is_ok() {
                    errors.add(field_name(id), "有持股時必須填金額");
                }
                holdings.push((id, Holding { quantity, cost }));
            }
            (Ok(None), Ok(None)) if mode == Mode::New => {
                errors.add(
                    quantity_field(id),
                    format!("請填寫{}（可填 0）", unit.noun()),
                );
                errors.add(cost_field(id), "請填寫投入成本（可填 0）");
            }
            (Ok(None), Ok(None)) => {}
            (Ok(None), _) => errors.add(quantity_field(id), format!("請填寫{}", unit.noun())),
            (_, Ok(None)) => errors.add(cost_field(id), "請填寫投入成本"),
            _ => {}
        }
    }

    let note = note.trim();
    if note.chars().count() > NOTE_MAX_CHARS {
        errors.add("note", format!("備註最多 {NOTE_MAX_CHARS} 個字"));
    }

    errors.into_result(SnapshotDraft {
        note: (!note.is_empty()).then(|| note.to_string()),
        amounts,
        holdings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account::Category;

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    fn account(
        id: i64,
        category: Category,
        sort_order: i64,
        opened: &str,
        closed: Option<&str>,
    ) -> Account {
        Account {
            id,
            name: format!("a{id}"),
            category,
            institution: None,
            opened: m(opened),
            closed: closed.map(m),
            sort_order,
            symbol: None,
            debt: Default::default(),
        }
    }

    fn inputs(pairs: &[(i64, &str)]) -> HashMap<i64, EntryInput> {
        pairs
            .iter()
            .map(|&(id, v)| {
                (
                    id,
                    EntryInput {
                        amount: v.to_string(),
                        ..Default::default()
                    },
                )
            })
            .collect()
    }

    fn plain(ids: &[i64]) -> Vec<FormRow> {
        ids.iter().map(|&id| FormRow { id, unit: None }).collect()
    }

    #[test]
    fn field_names_round_trip() {
        assert_eq!(field_name(12), "amount-12");
        assert_eq!(quantity_field(12), "quantity-12");
        assert_eq!(cost_field(12), "cost-12");
        assert_eq!(
            parse_field_name("amount-12"),
            Some((EntryField::Amount, 12))
        );
        assert_eq!(
            parse_field_name("quantity-3"),
            Some((EntryField::Quantity, 3))
        );
        assert_eq!(parse_field_name("cost-3"), Some((EntryField::Cost, 3)));
        assert_eq!(parse_field_name("note"), None);
        assert_eq!(parse_field_name("amount-x"), None);
        assert_eq!(parse_field_name("other-1"), None);
    }

    fn holding_input(amount: &str, quantity: &str, cost: &str) -> EntryInput {
        EntryInput {
            amount: amount.into(),
            quantity: quantity.into(),
            cost: cost.into(),
        }
    }

    #[test]
    fn holdings_rules() {
        let rows = [FormRow {
            id: 1,
            unit: Some(Unit::Shares),
        }];
        let run = |mode, input: EntryInput| {
            validate_entries(mode, &rows, &HashMap::from([(1, input)]), "")
        };

        let d = run(Mode::New, holding_input("96,900", "1,000", "90,000")).unwrap();
        assert_eq!(d.amounts, [(1, 96_900)]);
        assert_eq!(
            d.holdings,
            [(
                1,
                Holding {
                    quantity: 1_000,
                    cost: 90_000
                }
            )]
        );
        // 賣光：0 股
        assert!(run(Mode::New, holding_input("0", "0", "0")).is_ok());

        // 新增時必填
        let e = run(Mode::New, holding_input("100", "", "")).unwrap_err();
        assert!(e.get("quantity-1").is_some() && e.get("cost-1").is_some());
        // 編輯時可留空，維持未填
        let d = run(Mode::Edit, holding_input("100", "", "")).unwrap();
        assert!(d.holdings.is_empty());
        // 兩格要一起填
        let e = run(Mode::Edit, holding_input("100", "10", "")).unwrap_err();
        assert_eq!(e.get("cost-1"), Some("請填寫投入成本"));
        // 不可為負、不可有小數
        let e = run(Mode::Edit, holding_input("100", "-1", "1.5")).unwrap_err();
        assert_eq!(e.get("quantity-1"), Some("不能為負數"));
        assert_eq!(e.get("cost-1"), Some("請輸入整數金額"));
        // 有持股就要有金額
        let e = run(Mode::Edit, holding_input("", "10", "100")).unwrap_err();
        assert_eq!(e.get("amount-1"), Some("有持股時必須填金額"));
        // 金額格式錯誤時只顯示格式錯誤
        let e = run(Mode::Edit, holding_input("abc", "10", "100")).unwrap_err();
        assert_eq!(e.get("amount-1"), Some("請輸入整數金額"));

        // 沒有標的的帳戶：持股欄位忽略
        let d = validate_entries(
            Mode::New,
            &plain(&[1]),
            &HashMap::from([(1, holding_input("5", "10", "100"))]),
            "",
        )
        .unwrap();
        assert!(d.holdings.is_empty());
    }

    #[test]
    fn month_not_in_future() {
        let now = m("2026-12");
        assert_eq!(validate_month("2026-12", now), Ok(now));
        assert_eq!(validate_month("2020-01", now), Ok(m("2020-01")));
        assert!(validate_month("2027-01", now).is_err());
        assert!(validate_month("", now).is_err());
    }

    #[test]
    fn reference_is_nearest_earlier_snapshot() {
        let months = [m("2026-03"), m("2026-04"), m("2026-07")];
        assert_eq!(reference_month(m("2026-05"), &months), Some(m("2026-04")));
        assert_eq!(reference_month(m("2026-07"), &months), Some(m("2026-04")));
        assert_eq!(reference_month(m("2026-08"), &months), Some(m("2026-07")));
        assert_eq!(reference_month(m("2026-03"), &months), None);
    }

    #[test]
    fn next_is_nearest_later_snapshot() {
        let months = [m("2026-03"), m("2026-04"), m("2026-07")];
        assert_eq!(next_month(m("2026-04"), &months), Some(m("2026-07")));
        assert_eq!(next_month(m("2026-02"), &months), Some(m("2026-03")));
        assert_eq!(next_month(m("2026-07"), &months), None);
    }

    #[test]
    fn unfilled_are_surviving_accounts_without_amount() {
        let accounts = [
            account(1, Category::Deposit, 0, "2026-03", None),
            account(2, Category::Investment, 0, "2026-03", Some("2026-05")),
            account(3, Category::Investment, 1, "2026-03", None),
            account(4, Category::Deposit, 1, "2026-08", None),
        ];
        let ids = |month: &str, entries: &[i64]| -> Vec<i64> {
            let entries: HashMap<i64, i64> = entries.iter().map(|&id| (id, 0)).collect();
            unfilled_accounts(m(month), &accounts, &entries)
                .iter()
                .map(|a| a.id)
                .collect()
        };
        assert_eq!(ids("2026-04", &[1, 2, 3]), Vec::<i64>::new());
        assert_eq!(ids("2026-04", &[2]), [1, 3]);
        // 已封存與尚未開立的帳戶不算未填
        assert_eq!(ids("2026-06", &[1, 3]), Vec::<i64>::new());
    }

    #[test]
    fn form_lists_surviving_accounts_in_order() {
        let accounts = [
            account(1, Category::LongTermDebt, 0, "2026-03", None),
            account(2, Category::Investment, 1, "2026-03", None),
            account(3, Category::Investment, 0, "2026-03", Some("2026-05")), // 短債基金A
            account(4, Category::Deposit, 0, "2026-03", None),
            account(5, Category::Deposit, 1, "2026-08", None), // 8 月才開立
        ];
        let ids = |month: &str, has: &[i64]| -> Vec<i64> {
            form_accounts(m(month), &accounts, |id| has.contains(&id))
                .iter()
                .map(|a| a.id)
                .collect()
        };
        assert_eq!(ids("2026-04", &[]), [4, 3, 2, 1]);
        assert_eq!(ids("2026-05", &[]), [4, 2, 1]);
        assert_eq!(ids("2026-08", &[]), [4, 5, 2, 1]);
        // 已有金額者一律列出
        assert_eq!(ids("2026-05", &[3]), [4, 3, 2, 1]);
    }

    #[test]
    fn new_requires_every_row() {
        let e = validate_entries(
            Mode::New,
            &plain(&[1, 2, 3]),
            &inputs(&[(1, "100"), (2, "")]),
            "",
        )
        .unwrap_err();
        assert!(e.get("amount-1").is_none());
        assert!(e.get("amount-2").is_some());
        assert!(e.get("amount-3").is_some(), "沒送出的欄位視為空白");

        let d = validate_entries(
            Mode::New,
            &plain(&[1, 2]),
            &inputs(&[(1, "123,456"), (2, "0")]),
            " 月底 ",
        )
        .unwrap();
        assert_eq!(d.amounts, [(1, 123_456), (2, 0)]);
        assert_eq!(d.note.as_deref(), Some("月底"));
    }

    #[test]
    fn edit_allows_blank() {
        let d = validate_entries(
            Mode::Edit,
            &plain(&[1, 2]),
            &inputs(&[(1, "-500"), (2, "")]),
            "",
        )
        .unwrap();
        assert_eq!(d.amounts, [(1, -500)]);
        assert_eq!(d.note, None);
    }

    #[test]
    fn rejects_bad_amounts_unknown_accounts_and_long_note() {
        let e = validate_entries(Mode::Edit, &plain(&[1]), &inputs(&[(1, "1.5")]), "").unwrap_err();
        assert_eq!(e.get("amount-1"), Some("請輸入整數金額"));

        let e = validate_entries(Mode::Edit, &plain(&[1]), &inputs(&[(1, "1"), (9, "1")]), "")
            .unwrap_err();
        assert!(e.get("form").is_some());

        let e =
            validate_entries(Mode::Edit, &plain(&[]), &inputs(&[]), &"字".repeat(201)).unwrap_err();
        assert!(e.get("note").is_some());
    }
}
