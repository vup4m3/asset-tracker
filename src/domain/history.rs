//! 單一帳戶的歷史：帳戶在各月份的金額，給走勢圖與逐月表格使用。
//!
//! 範圍為「有快照、且帳戶在該月存續或有金額」的第一個到最後一個月份，中間每個月都列出：
//! 沒有快照的月份折線斷開、不補值；有快照但沒有金額的月份標示「未填」或「未列入」，不當成 0。

use std::collections::BTreeMap;

use super::account::Account;
use super::change::{account_change, AccountChange};
use super::holding::{Flow, Holding};
use super::month::Month;
use super::snapshot::reference_month;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// 快照中有金額；`change` 為與上月快照相比的差額（上月快照也有金額時才有）。
    /// 有標的的帳戶另有持股，以及與上月快照相比的實際投入／市值變動（兩張都有金額與持股時才有）
    Amount {
        amount: i64,
        change: Option<i64>,
        holding: Option<Holding>,
        flow: Option<Flow>,
    },
    /// 有快照、帳戶在該月存續，但沒有金額
    Unfilled,
    /// 有快照，但帳戶在該月不存續、也沒有金額
    NotListed,
    /// 該月沒有快照
    NoSnapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryPoint {
    pub month: Month,
    pub entry: Entry,
}

/// `snapshot_months`：所有快照的月份；`amounts`：此帳戶在各快照的金額（月份, 金額）；
/// `holdings`：此帳戶在各快照的持股。
pub fn account_history(
    account: &Account,
    snapshot_months: &[Month],
    amounts: &[(Month, i64)],
    holdings: &[(Month, Holding)],
) -> Vec<HistoryPoint> {
    let amounts: BTreeMap<Month, i64> = amounts.iter().copied().collect();
    let holdings: BTreeMap<Month, Holding> = holdings.iter().copied().collect();
    let position = |m: Month| amounts.get(&m).copied().zip(holdings.get(&m).copied());
    let mut months = snapshot_months.to_vec();
    months.sort();
    months.dedup();

    let relevant = months
        .iter()
        .copied()
        .filter(|&m| account.survives_in(m) || amounts.contains_key(&m));
    let (Some(first), Some(last)) = (relevant.clone().min(), relevant.max()) else {
        return Vec::new();
    };

    let mut points = Vec::new();
    let mut month = first;
    while month <= last {
        let entry = if months.binary_search(&month).is_err() {
            Entry::NoSnapshot
        } else if let Some(&amount) = amounts.get(&month) {
            let reference = reference_month(month, &months);
            let previous = reference.and_then(|p| amounts.get(&p).copied());
            let change = match account_change(Some(amount), previous) {
                Some(AccountChange::Delta(d)) => Some(d),
                _ => None,
            };
            let flow = position(month)
                .zip(reference.and_then(position))
                .map(|(c, p)| Flow::between(c, p));
            Entry::Amount {
                amount,
                change,
                holding: holdings.get(&month).copied(),
                flow,
            }
        } else if account.survives_in(month) {
            Entry::Unfilled
        } else {
            Entry::NotListed
        };
        points.push(HistoryPoint { month, entry });
        month = month.next();
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account::Category;

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    fn account(opened: &str, closed: Option<&str>) -> Account {
        Account {
            id: 1,
            name: "短債基金A".into(),
            category: Category::Investment,
            institution: None,
            opened: m(opened),
            closed: closed.map(m),
            sort_order: 0,
            symbol: None,
            debt: Default::default(),
        }
    }

    fn entries(points: &[HistoryPoint]) -> Vec<(String, Entry)> {
        points
            .iter()
            .map(|p| (p.month.to_string(), p.entry))
            .collect()
    }

    #[test]
    fn closed_account_spans_its_lifetime_only() {
        let a = account("2026-03", Some("2026-05"));
        let months = [m("2026-03"), m("2026-04"), m("2026-05"), m("2026-06")];
        let points = account_history(
            &a,
            &months,
            &[(m("2026-03"), 50_812), (m("2026-04"), 51_036)],
            &[],
        );
        assert_eq!(
            entries(&points),
            [
                (
                    "2026-03".into(),
                    Entry::Amount {
                        amount: 50_812,
                        change: None,
                        holding: None,
                        flow: None
                    }
                ),
                (
                    "2026-04".into(),
                    Entry::Amount {
                        amount: 51_036,
                        change: Some(224),
                        holding: None,
                        flow: None
                    }
                ),
            ]
        );
    }

    #[test]
    fn skipped_months_and_unfilled() {
        let a = account("2026-01", None);
        // 2026-01 有快照沒金額（未填）、2026-02 沒有快照、2026-03 有金額但上月快照沒有
        let months = [m("2026-04"), m("2026-01"), m("2026-03")];
        let points = account_history(&a, &months, &[(m("2026-03"), 10), (m("2026-04"), 7)], &[]);
        assert_eq!(
            entries(&points),
            [
                ("2026-01".into(), Entry::Unfilled),
                ("2026-02".into(), Entry::NoSnapshot),
                (
                    "2026-03".into(),
                    Entry::Amount {
                        amount: 10,
                        change: None,
                        holding: None,
                        flow: None
                    }
                ),
                (
                    "2026-04".into(),
                    Entry::Amount {
                        amount: 7,
                        change: Some(-3),
                        holding: None,
                        flow: None
                    }
                ),
            ]
        );
    }

    #[test]
    fn change_compares_with_nearest_earlier_snapshot() {
        let a = account("2026-01", None);
        let months = [m("2026-01"), m("2026-03")];
        let points = account_history(
            &a,
            &months,
            &[(m("2026-01"), 100), (m("2026-03"), 250)],
            &[],
        );
        assert_eq!(points[1].entry, Entry::NoSnapshot);
        assert_eq!(
            points[2].entry,
            Entry::Amount {
                amount: 250,
                change: Some(150),
                holding: None,
                flow: None
            }
        );
    }

    #[test]
    fn holdings_and_flows() {
        let a = account("2026-01", None);
        let months = [m("2026-01"), m("2026-02"), m("2026-03")];
        let h = |quantity, cost| Holding { quantity, cost };
        let points = account_history(
            &a,
            &months,
            &[(m("2026-01"), 95), (m("2026-02"), 150), (m("2026-03"), 160)],
            // 2026-02 持股未填
            &[(m("2026-01"), h(10, 90)), (m("2026-03"), h(15, 140))],
        );
        let flows: Vec<Option<Flow>> = points
            .iter()
            .map(|p| match p.entry {
                Entry::Amount { flow, .. } => flow,
                _ => None,
            })
            .collect();
        // 上月快照（2026-02）沒有持股：不算
        assert_eq!(flows, [None, None, None]);
        assert!(matches!(
            points[2].entry,
            Entry::Amount {
                holding: Some(Holding {
                    quantity: 15,
                    cost: 140
                }),
                ..
            }
        ));

        let points = account_history(
            &a,
            &months,
            &[(m("2026-01"), 95), (m("2026-02"), 150)],
            &[(m("2026-01"), h(10, 90)), (m("2026-02"), h(15, 140))],
        );
        assert!(matches!(
            points[1].entry,
            Entry::Amount {
                flow: Some(Flow {
                    invested: 50,
                    market: 5
                }),
                ..
            }
        ));
    }

    #[test]
    fn no_relevant_snapshots() {
        let a = account("2026-06", None);
        assert!(account_history(&a, &[m("2026-03")], &[], &[]).is_empty());
        assert!(account_history(&a, &[], &[], &[]).is_empty());
    }
}
