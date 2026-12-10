//! HTTP handler：解析輸入 → 呼叫 db / domain → 渲染模板。

mod account_history;
mod accounts;
mod assets;
mod csrf;
mod data;
mod snapshot_view;
mod snapshots;
mod trends;

use std::time::{SystemTime, UNIX_EPOCH};

use askama::Template;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::middleware;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;

use crate::domain::month::{Month, TAIPEI_UTC_OFFSET_SECS};
use crate::domain::time::LocalDateTime;
use crate::error::AppError;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(snapshot_view::home))
        .route("/accounts", get(accounts::list).post(accounts::create))
        .route("/accounts/new", get(accounts::new_form))
        .route(
            "/accounts/{id}",
            get(account_history::page).post(accounts::update),
        )
        .route("/accounts/{id}/edit", get(accounts::edit_form))
        .route("/accounts/{id}/close", post(accounts::close))
        .route("/accounts/{id}/reopen", post(accounts::reopen))
        .route("/accounts/{id}/delete", post(accounts::delete))
        .route("/accounts/{id}/move", post(accounts::move_account))
        .route(
            "/snapshots",
            get(|| async { Redirect::to("/") }).post(snapshots::create),
        )
        .route("/snapshots/new", get(snapshots::new_form))
        .route("/snapshots/market-value", get(snapshots::market_value_cell))
        .route(
            "/snapshots/{month}",
            get(snapshot_view::show).post(snapshots::update),
        )
        .route("/snapshots/{month}/edit", get(snapshots::edit_form))
        .route("/snapshots/{month}/delete", post(snapshots::delete))
        .route("/trends", get(trends::page))
        .route("/data", get(data::page))
        .route("/data/export.json", get(data::export_json))
        .route("/data/export.csv", get(data::export_csv))
        .route(
            "/data/import",
            post(data::import).layer(DefaultBodyLimit::max(data::UPLOAD_LIMIT)),
        )
        .route(
            "/data/import/confirm",
            post(data::confirm).layer(DefaultBodyLimit::max(data::UPLOAD_LIMIT)),
        )
        .route("/static/{*path}", get(assets::serve))
        .layer(middleware::from_fn(csrf::check_origin))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 顯示用金額（千分位，負數另加樣式）。
struct Amount {
    text: String,
    negative: bool,
}

impl From<i64> for Amount {
    fn from(v: i64) -> Self {
        Self {
            text: crate::domain::money::format_amount(v),
            negative: v < 0,
        }
    }
}

impl Amount {
    /// 差額：正數加「+」。
    fn signed(v: i64) -> Self {
        Self {
            text: crate::domain::money::format_signed_amount(v),
            negative: v < 0,
        }
    }
}

/// 台北時間的本月。
fn current_month() -> Month {
    Month::from_unix_secs(unix_now(), TAIPEI_UTC_OFFSET_SECS)
}

/// 台北時間的現在。
fn now_local() -> LocalDateTime {
    LocalDateTime::from_unix_secs(unix_now(), TAIPEI_UTC_OFFSET_SECS)
}

/// 渲染模板並帶上狀態碼。
fn render(status: StatusCode, page: &impl Template) -> Result<Response, AppError> {
    Ok((status, Html(page.render()?)).into_response())
}
