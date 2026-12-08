//! HTTP handler：解析輸入 → 呼叫 db / domain → 渲染模板。

mod accounts;
mod assets;
mod csrf;
mod snapshot_view;
mod snapshots;

use std::time::{SystemTime, UNIX_EPOCH};

use askama::Template;
use axum::http::StatusCode;
use axum::middleware;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;

use crate::domain::month::{Month, TAIPEI_UTC_OFFSET_SECS};
use crate::error::AppError;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(snapshot_view::home))
        .route("/accounts", get(accounts::list).post(accounts::create))
        .route("/accounts/new", get(accounts::new_form))
        .route("/accounts/{id}", post(accounts::update))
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
        .route(
            "/snapshots/{month}",
            get(snapshot_view::show).post(snapshots::update),
        )
        .route("/snapshots/{month}/edit", get(snapshots::edit_form))
        .route("/snapshots/{month}/delete", post(snapshots::delete))
        .route("/static/{*path}", get(assets::serve))
        .layer(middleware::from_fn(csrf::check_origin))
}

/// 台北時間的本月。
fn current_month() -> Month {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Month::from_unix_secs(secs, TAIPEI_UTC_OFFSET_SECS)
}

/// 渲染模板並帶上狀態碼。
fn render(status: StatusCode, page: &impl Template) -> Result<Response, AppError> {
    Ok((status, Html(page.render()?)).into_response())
}
