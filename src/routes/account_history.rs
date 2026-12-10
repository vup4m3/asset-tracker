//! 單一帳戶的歷史走勢：金額折線圖，附逐月表格。

use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::{render, Amount};
use crate::db;
use crate::domain::account::{Account, Kind};
use crate::domain::debt;
use crate::domain::history::{account_history, Entry};
use crate::domain::holding::{format_average_cost, unrealized, Unit};
use crate::domain::money::format_amount;
use crate::domain::month::Month;
use crate::error::AppError;
use crate::AppState;

/// 有金額的一列。
struct AmountRow {
    /// 原始金額，給圖表使用
    value: i64,
    amount: Amount,
    /// 與上月快照相比；上月快照沒有金額時為 `None`
    change: Option<Amount>,
    /// 有標的的帳戶：該月的持股（未填為 `None`）
    holding: Option<HoldingView>,
    /// 與上月快照相比的實際投入、市值變動
    flow: Option<(Amount, Amount)>,
}

enum RowView {
    Amount(Box<AmountRow>),
    /// 「未填」或「未列入」
    Badge(&'static str),
    NoSnapshot,
}

struct HoldingView {
    quantity: String,
    cost: String,
    /// 平均成本；股數為 0 時為「—」
    average: String,
    unrealized: Amount,
}

struct Row {
    month: String,
    view: RowView,
}

/// 債務帳戶的還款條件與預估還清日。
struct DebtView {
    rate: Option<String>,
    payment: Option<String>,
    due_day: Option<String>,
    /// 預估還清日；沒有每月應繳或沒有金額時為說明文字
    payoff: String,
}

fn debt_view(account: &Account, amounts: &[(Month, i64)]) -> Option<DebtView> {
    let terms = account.debt;
    if account.kind() != Kind::Liability || account.is_closed() || terms.is_empty() {
        return None;
    }
    let payoff = match (amounts.last(), terms.payment) {
        (_, None) => "填寫每月應繳後可估算".to_string(),
        (None, Some(_)) => "還沒有任何快照金額，無法估算".to_string(),
        (Some(&(month, balance)), Some(_)) => match debt::payoff(balance, month, terms) {
            Some(p) => format!(
                "{}（依 {month} 的金額 {} 逐月模擬）",
                p.describe(),
                format_amount(balance)
            ),
            None => String::new(),
        },
    };
    Some(DebtView {
        rate: terms.rate.map(debt::format_rate),
        payment: terms.payment.map(format_amount),
        due_day: terms.due_day.map(debt::describe_due_day),
        payoff,
    })
}

#[derive(Template)]
#[template(path = "accounts/history.html")]
struct HistoryPage {
    id: i64,
    name: String,
    kind: &'static str,
    category: &'static str,
    institution: Option<String>,
    /// 標的；有標的時表格加上持股欄位
    symbol: Option<String>,
    quantity_label: &'static str,
    average_label: &'static str,
    opened: String,
    closed: Option<String>,
    rows: Vec<Row>,
    /// 有金額的月份數；至少 2 個才畫折線
    with_amount: usize,
    debt: Option<DebtView>,
}

pub async fn page(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    let account = db::accounts::get(&state.pool, id)
        .await?
        .ok_or(AppError::NotFound)?;
    let months: Vec<Month> = db::snapshots::list(&state.pool)
        .await?
        .iter()
        .map(|s| s.month)
        .collect();
    let amounts = db::snapshots::account_entries(&state.pool, id).await?;
    let holdings = db::snapshots::account_holdings(&state.pool, id).await?;
    let unit = account
        .symbol
        .as_ref()
        .and_then(|_| Unit::of(account.category));
    let rows: Vec<Row> = account_history(&account, &months, &amounts, &holdings)
        .into_iter()
        .map(|p| Row {
            month: p.month.to_string(),
            view: match p.entry {
                Entry::Amount {
                    amount,
                    change,
                    holding,
                    flow,
                } => RowView::Amount(Box::new(AmountRow {
                    value: amount,
                    amount: amount.into(),
                    change: change.map(Amount::signed),
                    holding: holding.map(|h| HoldingView {
                        quantity: format_amount(h.quantity),
                        cost: format_amount(h.cost),
                        average: unit
                            .and_then(|u| format_average_cost(u, h))
                            .unwrap_or_else(|| "—".into()),
                        unrealized: Amount::signed(unrealized(amount, h)),
                    }),
                    flow: flow.map(|f| (Amount::signed(f.invested), Amount::signed(f.market))),
                })),
                Entry::Unfilled => RowView::Badge("未填"),
                Entry::NotListed => RowView::Badge("未列入"),
                Entry::NoSnapshot => RowView::NoSnapshot,
            },
        })
        .collect();
    let debt = debt_view(&account, &amounts);
    render(
        StatusCode::OK,
        &HistoryPage {
            id,
            kind: account.kind().label(),
            category: account.category.as_str(),
            institution: account.institution,
            symbol: account.symbol,
            quantity_label: unit.map_or("", Unit::label),
            average_label: unit.map_or("", Unit::average_label),
            opened: account.opened.to_string(),
            closed: account.closed.map(|m| m.to_string()),
            with_amount: amounts.len(),
            debt,
            rows,
            name: account.name,
        },
    )
}
