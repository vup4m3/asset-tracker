//! 單一帳戶的歷史走勢：金額折線圖，附逐月表格。

use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::{render, Amount};
use crate::db;
use crate::domain::history::{account_history, Entry};
use crate::domain::month::Month;
use crate::error::AppError;
use crate::AppState;

enum RowView {
    Amount {
        /// 原始金額，給圖表使用
        value: i64,
        amount: Amount,
        /// 與上月快照相比；上月快照沒有金額時為 `None`
        change: Option<Amount>,
    },
    /// 「未填」或「未列入」
    Badge(&'static str),
    NoSnapshot,
}

struct Row {
    month: String,
    view: RowView,
}

#[derive(Template)]
#[template(path = "accounts/history.html")]
struct HistoryPage {
    id: i64,
    name: String,
    kind: &'static str,
    category: &'static str,
    institution: Option<String>,
    opened: String,
    closed: Option<String>,
    rows: Vec<Row>,
    /// 有金額的月份數；至少 2 個才畫折線
    with_amount: usize,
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
    let rows: Vec<Row> = account_history(&account, &months, &amounts)
        .into_iter()
        .map(|p| Row {
            month: p.month.to_string(),
            view: match p.entry {
                Entry::Amount { amount, change } => RowView::Amount {
                    value: amount,
                    amount: amount.into(),
                    change: change.map(Amount::signed),
                },
                Entry::Unfilled => RowView::Badge("未填"),
                Entry::NotListed => RowView::Badge("未列入"),
                Entry::NoSnapshot => RowView::NoSnapshot,
            },
        })
        .collect();
    render(
        StatusCode::OK,
        &HistoryPage {
            id,
            kind: account.kind().label(),
            category: account.category.as_str(),
            institution: account.institution,
            opened: account.opened.to_string(),
            closed: account.closed.map(|m| m.to_string()),
            with_amount: amounts.len(),
            rows,
            name: account.name,
        },
    )
}
