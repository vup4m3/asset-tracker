//! 趨勢頁：淨資產、資產合計、債務合計的折線圖，附逐月表格。

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;

use super::{render, Amount};
use crate::db;
use crate::domain::money::format_percent;
use crate::domain::month::Month;
use crate::domain::trend;
use crate::error::AppError;
use crate::AppState;

/// 一個月的數值；`value` 為原始金額，給圖表使用。
struct Cell {
    value: i64,
    amount: Amount,
}

impl From<i64> for Cell {
    fn from(value: i64) -> Self {
        Self {
            value,
            amount: value.into(),
        }
    }
}

struct Values {
    net_worth: Cell,
    assets: Cell,
    liabilities: Cell,
    debt_ratio: String,
}

struct TrendRow {
    month: String,
    /// `None` = 該月沒有快照
    values: Option<Values>,
}

#[derive(Template)]
#[template(path = "trends.html")]
struct TrendsPage {
    rows: Vec<TrendRow>,
    snapshots: usize,
}

pub async fn page(State(state): State<AppState>) -> Result<Response, AppError> {
    let months: Vec<Month> = db::snapshots::list(&state.pool)
        .await?
        .iter()
        .map(|s| s.month)
        .collect();
    let entries = db::snapshots::all_categorized_entries(&state.pool).await?;
    let rows = trend::monthly(&months, &entries)
        .into_iter()
        .map(|p| TrendRow {
            month: p.month.to_string(),
            values: p.summary.map(|s| Values {
                net_worth: s.net_worth().into(),
                assets: s.assets().into(),
                liabilities: s.liabilities().into(),
                debt_ratio: s
                    .debt_ratio()
                    .map_or_else(|| "—".to_string(), |r| format_percent(r, 1)),
            }),
        })
        .collect();
    render(
        StatusCode::OK,
        &TrendsPage {
            rows,
            snapshots: months.len(),
        },
    )
}
