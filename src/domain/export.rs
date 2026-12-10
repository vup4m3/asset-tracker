//! CSV 匯出：一行一筆金額，給 Excel／試算表使用（只匯出，不匯入）。

use super::account::{Account, Kind};
use super::backup::SnapshotData;

/// UTF-8 BOM：讓 Excel 以 UTF-8 開啟、中文不亂碼。
const BOM: &str = "\u{feff}";

/// 欄位：月份, 種類, 分類, 帳戶, 機構, 金額。依月份、分類、帳戶順序排列。
pub fn to_csv(accounts: &[Account], snapshots: &[SnapshotData]) -> String {
    let by_id: std::collections::HashMap<i64, &Account> =
        accounts.iter().map(|a| (a.id, a)).collect();
    let mut snaps: Vec<&SnapshotData> = snapshots.iter().collect();
    snaps.sort_by_key(|s| s.month);

    let mut out = String::from(BOM);
    out.push_str("月份,種類,分類,帳戶,機構,金額\r\n");
    for s in snaps {
        let mut rows: Vec<(&Account, i64)> = s
            .entries
            .iter()
            .filter_map(|&(id, amount)| by_id.get(&id).map(|a| (*a, amount)))
            .collect();
        rows.sort_by_key(|(a, _)| (a.category.index(), a.sort_order, a.id));
        for (a, amount) in rows {
            let kind = match a.kind() {
                Kind::Asset => "資產",
                Kind::Liability => "債務",
            };
            let fields = [
                s.month.to_string(),
                kind.to_string(),
                a.category.as_str().to_string(),
                a.name.clone(),
                a.institution.clone().unwrap_or_default(),
                amount.to_string(),
            ];
            let line: Vec<String> = fields.iter().map(|f| escape(f)).collect();
            out.push_str(&line.join(","));
            out.push_str("\r\n");
        }
    }
    out
}

/// RFC 4180：含逗號、引號或換行時加雙引號，內部引號加倍。
/// 以 `=`、`+`、`-`、`@` 開頭的文字前加單引號，避免被試算表當成公式執行。
fn escape(field: &str) -> String {
    let is_number = field.parse::<i64>().is_ok();
    let field = if !is_number && field.starts_with(['=', '+', '-', '@']) {
        format!("'{field}")
    } else {
        field.to_string()
    };
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account::Category;
    use crate::domain::month::Month;

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    fn account(id: i64, name: &str, category: Category, institution: Option<&str>) -> Account {
        Account {
            id,
            name: name.into(),
            category,
            institution: institution.map(Into::into),
            opened: m("2026-03"),
            closed: None,
            sort_order: 0,
            symbol: None,
            debt: Default::default(),
        }
    }

    #[test]
    fn writes_bom_header_and_rows_in_order() {
        let accounts = [
            account(1, "信用貸款", Category::LongTermDebt, None),
            account(2, "甲銀行活存", Category::Deposit, Some("甲銀行")),
        ];
        let snapshots = [
            SnapshotData {
                month: m("2026-04"),
                note: None,
                entries: vec![(1, 500), (2, -20)],
                holdings: Default::default(),
            },
            SnapshotData {
                month: m("2026-03"),
                note: None,
                entries: vec![(2, 1_000)],
                holdings: Default::default(),
            },
        ];
        let csv = to_csv(&accounts, &snapshots);
        assert_eq!(
            csv,
            "\u{feff}月份,種類,分類,帳戶,機構,金額\r\n\
             2026-03,資產,存款,甲銀行活存,甲銀行,1000\r\n\
             2026-04,資產,存款,甲銀行活存,甲銀行,-20\r\n\
             2026-04,債務,長期債務,信用貸款,,500\r\n"
        );
    }

    #[test]
    fn escapes_special_characters_and_formulas() {
        assert_eq!(escape("A,B"), "\"A,B\"");
        assert_eq!(escape("說\"明\""), "\"說\"\"明\"\"\"");
        assert_eq!(escape("=1+1"), "'=1+1");
        assert_eq!(escape("-500"), "-500");
        assert_eq!(escape("@x"), "'@x");
    }
}
