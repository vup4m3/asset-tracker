//! 帳戶：種類、分類，以及新增／編輯／封存／取消封存／刪除的規則。
//! 名詞定義見 GLOSSARY.md，規則見 docs/adr/0001。

use super::debt::{self, DebtInput, DebtTerms};
use super::form::FieldErrors;
use super::holding::parse_symbol;
use super::month::Month;

const NAME_MAX_CHARS: usize = 50;
const INSTITUTION_MAX_CHARS: usize = 50;

/// 種類：建立後不可變更。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Asset,
    Liability,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Asset, Kind::Liability];

    /// 資料庫中的值。
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Asset => "asset",
            Kind::Liability => "liability",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Asset => "資產",
            Kind::Liability => "債務",
        }
    }

    pub fn categories(self) -> &'static [Category] {
        match self {
            Kind::Asset => &[Category::Deposit, Category::Investment, Category::Crypto],
            Kind::Liability => &[Category::ShortTermDebt, Category::LongTermDebt],
        }
    }
}

/// 分類：固定五個，不可自訂。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Deposit,
    Investment,
    Crypto,
    ShortTermDebt,
    LongTermDebt,
}

impl Category {
    /// 顯示順序。
    pub const ALL: [Category; 5] = [
        Category::Deposit,
        Category::Investment,
        Category::Crypto,
        Category::ShortTermDebt,
        Category::LongTermDebt,
    ];

    /// 資料庫中的值，同時也是介面上的名稱。
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Deposit => "存款",
            Category::Investment => "投資",
            Category::Crypto => "加密資產",
            Category::ShortTermDebt => "近期債務",
            Category::LongTermDebt => "長期債務",
        }
    }

    /// ASCII 代碼，用於 HTML id 與表單值。
    pub fn code(self) -> &'static str {
        match self {
            Category::Deposit => "deposit",
            Category::Investment => "investment",
            Category::Crypto => "crypto",
            Category::ShortTermDebt => "short-term-debt",
            Category::LongTermDebt => "long-term-debt",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }

    pub fn from_code(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.code() == s)
    }

    /// 在 `Category::ALL` 中的位置（顯示順序）。
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn kind(self) -> Kind {
        match self {
            Category::Deposit | Category::Investment | Category::Crypto => Kind::Asset,
            Category::ShortTermDebt | Category::LongTermDebt => Kind::Liability,
        }
    }
}

/// 一個帳戶。`closed` 為封存月份；`None` 表示未封存。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub category: Category,
    pub institution: Option<String>,
    pub opened: Month,
    pub closed: Option<Month>,
    pub sort_order: i64,
    /// 標的代號；`None` 表示只記金額
    pub symbol: Option<String>,
    /// 還款條件（只有債務帳戶會有值）
    pub debt: DebtTerms,
}

impl Account {
    pub fn kind(&self) -> Kind {
        self.category.kind()
    }

    pub fn is_closed(&self) -> bool {
        self.closed.is_some()
    }

    /// 帳戶在該月份是否存續。
    pub fn survives_in(&self, month: Month) -> bool {
        self.opened <= month && self.closed.is_none_or(|c| month < c)
    }
}

/// 帳戶表單的原始輸入。
#[derive(Debug, Clone, Default)]
pub struct AccountInput<'a> {
    pub name: &'a str,
    /// `Category::code()`
    pub category: &'a str,
    pub institution: &'a str,
    /// `YYYY-MM`
    pub opened: &'a str,
    pub symbol: &'a str,
    /// 債務帳戶的還款條件；資產帳戶忽略
    pub debt: DebtInput<'a>,
}

/// 驗證通過的帳戶欄位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountFields {
    pub name: String,
    pub category: Category,
    pub institution: Option<String>,
    pub opened: Month,
    pub symbol: Option<String>,
    pub debt: DebtTerms,
}

/// 驗證時需要、只能從資料庫得知的事實。
#[derive(Debug, Clone, Copy, Default)]
pub struct AccountFacts {
    /// 同名帳戶已存在（不含自己）
    pub name_taken: bool,
    /// 最早一張列有此帳戶金額的快照月份
    pub first_entry: Option<Month>,
    /// 已有持股紀錄
    pub has_holdings: bool,
}

/// 名稱正規化：去除前後空白。查詢是否重名前先呼叫。
pub fn normalize_name(raw: &str) -> String {
    raw.trim().to_string()
}

/// 驗證新增帳戶。種類由分類決定。
pub fn validate_new(
    input: &AccountInput,
    facts: AccountFacts,
) -> Result<AccountFields, FieldErrors> {
    validate(input, None, facts)
}

/// 驗證編輯帳戶：種類不可變、開立月份不可晚於最早金額、也必須早於封存月份。
pub fn validate_edit(
    existing: &Account,
    input: &AccountInput,
    facts: AccountFacts,
) -> Result<AccountFields, FieldErrors> {
    validate(input, Some(existing), facts)
}

fn validate(
    input: &AccountInput,
    existing: Option<&Account>,
    facts: AccountFacts,
) -> Result<AccountFields, FieldErrors> {
    let mut errors = FieldErrors::default();

    let name = normalize_name(input.name);
    if name.is_empty() {
        errors.add("name", "請輸入名稱");
    } else if name.chars().count() > NAME_MAX_CHARS {
        errors.add("name", format!("名稱最多 {NAME_MAX_CHARS} 個字"));
    } else if facts.name_taken {
        errors.add("name", "已有同名帳戶（含已封存帳戶）");
    }

    let category = Category::from_code(input.category);
    match (category, existing) {
        (None, _) => errors.add("category", "請選擇分類"),
        (Some(c), Some(a)) if c.kind() != a.kind() => errors.add(
            "category",
            format!(
                "{}帳戶只能改為{}類的分類",
                a.kind().label(),
                a.kind().label()
            ),
        ),
        _ => {}
    }

    let institution = input.institution.trim();
    if institution.chars().count() > INSTITUTION_MAX_CHARS {
        errors.add(
            "institution",
            format!("機構最多 {INSTITUTION_MAX_CHARS} 個字"),
        );
    }

    let opened = Month::parse(input.opened);
    match opened {
        None => errors.add("opened", "請選擇開立月份"),
        Some(o) => {
            if let Some(first) = facts.first_entry.filter(|&f| o > f) {
                errors.add(
                    "opened",
                    format!("{first} 的快照已有此帳戶的金額，開立月份不能晚於 {first}"),
                );
            }
            if let Some(closed) = existing.and_then(|a| a.closed).filter(|&c| o >= c) {
                errors.add("opened", format!("開立月份必須早於封存月份 {closed}"));
            }
        }
    }

    let symbol = match category {
        Some(c) => match parse_symbol(c, input.symbol) {
            Ok(s) => s,
            Err(e) => {
                errors.add("symbol", e);
                None
            }
        },
        None => None,
    };
    if let (Some(a), Some(c)) = (existing, category) {
        if a.symbol.is_some() && c != a.category {
            errors.add("category", "有標的的帳戶不能變更分類，請先清除標的");
        }
        if a.symbol.is_some()
            && symbol.is_none()
            && facts.has_holdings
            && errors.get("symbol").is_none()
        {
            errors.add("symbol", "此帳戶已有持股紀錄，不能清除標的（可以修改代號）");
        }
    }

    let debt = match category.map(Category::kind) {
        Some(Kind::Liability) => debt::validate(input.debt, &mut errors),
        _ => DebtTerms::default(),
    };

    match (category, opened) {
        (Some(category), Some(opened)) => errors.into_result(AccountFields {
            name,
            category,
            institution: (!institution.is_empty()).then(|| institution.to_string()),
            opened,
            symbol,
            debt,
        }),
        _ => Err(errors),
    }
}

/// 封存表單的預設封存月份：下個月，但至少要晚於開立月份與最後一筆金額。
pub fn default_close_month(account: &Account, current: Month, last_entry: Option<Month>) -> Month {
    let mut month = current.next().max(account.opened.next());
    if let Some(last) = last_entry {
        month = month.max(last.next());
    }
    month
}

/// 驗證封存：封存月份必須晚於開立月份，也晚於最後一張列有此帳戶金額的快照。
pub fn validate_close(
    account: &Account,
    raw: &str,
    last_entry: Option<Month>,
) -> Result<Month, FieldErrors> {
    let mut errors = FieldErrors::default();
    if account.is_closed() {
        errors.add("closed", "帳戶已封存");
        return Err(errors);
    }
    let Some(month) = Month::parse(raw) else {
        errors.add("closed", "請選擇封存月份");
        return Err(errors);
    };
    if month <= account.opened {
        errors.add(
            "closed",
            format!("封存月份必須晚於開立月份 {}", account.opened),
        );
    } else if let Some(last) = last_entry.filter(|&l| month <= l) {
        errors.add(
            "closed",
            format!("{last} 的快照已有此帳戶的金額，封存月份必須晚於 {last}"),
        );
    }
    errors.into_result(month)
}

/// 取消封存只用來撤銷誤封存：封存月份當月或之後已有任何快照時拒絕。
pub fn check_reopen(account: &Account, latest_snapshot: Option<Month>) -> Result<(), String> {
    let Some(closed) = account.closed else {
        return Err("帳戶未封存".to_string());
    };
    match latest_snapshot {
        Some(latest) if latest >= closed => Err(format!(
            "封存月份 {closed} 之後已有快照（{latest}），無法取消封存。若重新買回，請新增一個帳戶。"
        )),
        _ => Ok(()),
    }
}

/// 只有完全沒有快照金額的帳戶可以刪除。
pub fn check_delete(entry_count: i64) -> Result<(), String> {
    if entry_count > 0 {
        Err(format!(
            "此帳戶已有 {entry_count} 筆快照金額，只能封存，不能刪除"
        ))
    } else {
        Ok(())
    }
}

/// 排序方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

impl Direction {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            _ => None,
        }
    }
}

/// 在同一分類的帳戶 id 清單（已依目前順序排列）中移動一格；已在頭尾則不動。
/// 回傳新的順序，呼叫端依索引重寫 sort_order。
pub fn reorder(ids: &[i64], id: i64, direction: Direction) -> Vec<i64> {
    let mut ids = ids.to_vec();
    if let Some(i) = ids.iter().position(|&x| x == id) {
        match direction {
            Direction::Up if i > 0 => ids.swap(i, i - 1),
            Direction::Down if i + 1 < ids.len() => ids.swap(i, i + 1),
            _ => {}
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    fn account(category: Category, opened: &str, closed: Option<&str>) -> Account {
        Account {
            id: 1,
            name: "短債基金A".into(),
            category,
            institution: None,
            opened: m(opened),
            closed: closed.map(m),
            sort_order: 0,
            symbol: None,
            debt: Default::default(),
        }
    }

    fn input<'a>(name: &'a str, category: &'a str, opened: &'a str) -> AccountInput<'a> {
        AccountInput {
            name,
            category,
            institution: "",
            opened,
            symbol: "",
            debt: Default::default(),
        }
    }

    #[test]
    fn symbol_rules() {
        // 只有投資分類可以設定標的
        let mut i = input("台股ETF", "investment", "2026-03");
        i.symbol = " 0050 ";
        let f = validate_new(&i, AccountFacts::default()).unwrap();
        assert_eq!(f.symbol.as_deref(), Some("0050"));
        i.category = "deposit";
        let e = validate_new(&i, AccountFacts::default()).unwrap_err();
        assert!(e.get("symbol").is_some());

        let mut etf = account(Category::Investment, "2026-03", None);
        etf.symbol = Some("0050".into());
        let with_holdings = AccountFacts {
            has_holdings: true,
            ..Default::default()
        };
        // 有標的：不能改分類
        let mut i = input("台股ETF", "deposit", "2026-03");
        let e = validate_edit(&etf, &i, AccountFacts::default()).unwrap_err();
        assert!(e.get("category").unwrap().contains("先清除標的"));
        // 可以修改代號
        i.category = "investment";
        i.symbol = "006208";
        let f = validate_edit(&etf, &i, with_holdings).unwrap();
        assert_eq!(f.symbol.as_deref(), Some("006208"));
        // 有持股紀錄：不能清除標的；沒有則可以
        i.symbol = "";
        assert!(validate_edit(&etf, &i, with_holdings)
            .unwrap_err()
            .get("symbol")
            .is_some());
        assert_eq!(
            validate_edit(&etf, &i, AccountFacts::default())
                .unwrap()
                .symbol,
            None
        );
    }

    #[test]
    fn category_codes_and_kinds_round_trip() {
        for c in Category::ALL {
            assert_eq!(Category::parse(c.as_str()), Some(c));
            assert_eq!(Category::from_code(c.code()), Some(c));
            assert_eq!(Category::ALL[c.index()], c, "ALL 的順序須與宣告順序一致");
            assert!(c.kind().categories().contains(&c));
        }
        assert_eq!(Category::parse("投資資產"), None);
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.as_str()), Some(k));
        }
    }

    #[test]
    fn survival() {
        let a = account(Category::Investment, "2026-03", Some("2026-05"));
        assert!(!a.survives_in(m("2026-02")));
        assert!(a.survives_in(m("2026-03")));
        assert!(a.survives_in(m("2026-04")));
        assert!(!a.survives_in(m("2026-05")));
        let open = account(Category::Investment, "2026-03", None);
        assert!(open.survives_in(m("2030-01")));
    }

    #[test]
    fn new_account_trims_and_derives_kind() {
        let mut i = input("  甲銀行活存 ", "deposit", "2026-03");
        i.institution = " 甲銀行 ";
        let f = validate_new(&i, AccountFacts::default()).unwrap();
        assert_eq!(f.name, "甲銀行活存");
        assert_eq!(f.category.kind(), Kind::Asset);
        assert_eq!(f.institution.as_deref(), Some("甲銀行"));
        assert_eq!(f.opened, m("2026-03"));

        let f = validate_new(
            &input("信用貸款", "long-term-debt", "2026-03"),
            AccountFacts::default(),
        )
        .unwrap();
        assert_eq!(f.institution, None);
        assert_eq!(f.category.kind(), Kind::Liability);
    }

    #[test]
    fn new_account_errors() {
        let e = validate_new(&input("  ", "nope", "2026"), AccountFacts::default()).unwrap_err();
        assert!(e.get("name").is_some());
        assert!(e.get("category").is_some());
        assert!(e.get("opened").is_some());

        let taken = AccountFacts {
            name_taken: true,
            ..Default::default()
        };
        let e = validate_new(&input("甲銀行活存", "deposit", "2026-03"), taken).unwrap_err();
        assert_eq!(e.get("name"), Some("已有同名帳戶（含已封存帳戶）"));

        let long = "字".repeat(51);
        let e =
            validate_new(&input(&long, "deposit", "2026-03"), AccountFacts::default()).unwrap_err();
        assert!(e.get("name").is_some());
    }

    #[test]
    fn edit_cannot_change_kind() {
        let a = account(Category::Investment, "2026-03", None);
        let e = validate_edit(
            &a,
            &input("x", "short-term-debt", "2026-03"),
            AccountFacts::default(),
        )
        .unwrap_err();
        assert!(e.get("category").is_some());
        // 同種類內可改分類
        assert!(validate_edit(
            &a,
            &input("x", "deposit", "2026-03"),
            AccountFacts::default()
        )
        .is_ok());
    }

    #[test]
    fn opened_not_after_first_entry() {
        let a = account(Category::Investment, "2026-03", None);
        let facts = AccountFacts {
            first_entry: Some(m("2026-03")),
            ..Default::default()
        };
        assert!(validate_edit(&a, &input("x", "investment", "2026-04"), facts).is_err());
        assert!(validate_edit(&a, &input("x", "investment", "2026-03"), facts).is_ok());
        // 往前改可以（舊快照會出現「未填」）
        assert!(validate_edit(&a, &input("x", "investment", "2025-12"), facts).is_ok());
    }

    #[test]
    fn opened_before_closed() {
        let a = account(Category::Investment, "2026-03", Some("2026-05"));
        assert!(validate_edit(
            &a,
            &input("x", "investment", "2026-05"),
            AccountFacts::default()
        )
        .is_err());
        assert!(validate_edit(
            &a,
            &input("x", "investment", "2026-04"),
            AccountFacts::default()
        )
        .is_ok());
    }

    #[test]
    fn close_rules() {
        let a = account(Category::Investment, "2026-03", None);
        assert_eq!(
            validate_close(&a, "2026-05", Some(m("2026-04"))),
            Ok(m("2026-05"))
        );
        assert!(validate_close(&a, "2026-04", Some(m("2026-04"))).is_err());
        assert!(validate_close(&a, "2026-03", None).is_err());
        assert!(validate_close(&a, "", None).is_err());
        let closed = account(Category::Investment, "2026-03", Some("2026-05"));
        assert!(validate_close(&closed, "2026-06", None).is_err());
    }

    #[test]
    fn default_close_month_respects_constraints() {
        let a = account(Category::Investment, "2026-03", None);
        assert_eq!(
            default_close_month(&a, m("2026-12"), Some(m("2026-07"))),
            m("2027-01")
        );
        assert_eq!(
            default_close_month(&a, m("2026-04"), Some(m("2026-07"))),
            m("2026-08")
        );
        assert_eq!(default_close_month(&a, m("2026-01"), None), m("2026-04"));
    }

    #[test]
    fn reopen_only_undoes_mistakes() {
        let closed = account(Category::Investment, "2026-03", Some("2026-05"));
        assert!(check_reopen(&closed, None).is_ok());
        assert!(check_reopen(&closed, Some(m("2026-04"))).is_ok());
        assert!(check_reopen(&closed, Some(m("2026-05"))).is_err());
        assert!(check_reopen(&closed, Some(m("2026-07"))).is_err());
        let open = account(Category::Investment, "2026-03", None);
        assert!(check_reopen(&open, None).is_err());
    }

    #[test]
    fn delete_only_without_entries() {
        assert!(check_delete(0).is_ok());
        assert!(check_delete(1).is_err());
    }

    #[test]
    fn reorder_moves_one_step() {
        let ids = [10, 20, 30];
        assert_eq!(reorder(&ids, 20, Direction::Up), [20, 10, 30]);
        assert_eq!(reorder(&ids, 20, Direction::Down), [10, 30, 20]);
        assert_eq!(reorder(&ids, 10, Direction::Up), [10, 20, 30]);
        assert_eq!(reorder(&ids, 30, Direction::Down), [10, 20, 30]);
        assert_eq!(reorder(&ids, 99, Direction::Up), [10, 20, 30]);
    }
}
