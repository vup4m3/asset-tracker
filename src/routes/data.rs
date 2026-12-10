//! 資料：匯出（完整備份 JSON、CSV）與匯入（以備份取代全部資料）。

use askama::Template;
use axum::extract::{Multipart, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Form;
use serde::Deserialize;

use super::{current_month, now_local, render};
use crate::db;
use crate::domain::backup::{self, Backup, ValidBackup};
use crate::domain::export;
use crate::domain::money::format_amount;
use crate::error::AppError;
use crate::prices::Source;
use crate::AppState;

/// 上傳與確認表單的大小上限。
pub const UPLOAD_LIMIT: usize = 5 * 1024 * 1024;

#[derive(Template)]
#[template(path = "data/index.html")]
struct DataPage {
    imported: bool,
    backup_file: Option<String>,
    errors: Vec<String>,
    prices: PriceStatus,
    notify: NotifyStatus,
}

/// 推播提醒的狀態。
struct NotifyStatus {
    host: Option<String>,
    /// 最近送出的：(時間, 標題)
    recent: Vec<(String, String)>,
}

async fn notify_status(state: &AppState) -> Result<NotifyStatus, AppError> {
    Ok(NotifyStatus {
        host: state.notify_host.clone(),
        recent: db::notifications::recent(&state.pool, 5)
            .await?
            .into_iter()
            .map(|(at, title)| (short_time(&at), title))
            .collect(),
    })
}

/// 收盤價的抓取狀態。
struct PriceStatus {
    enabled: bool,
    /// 有帳戶設定的標的
    symbols: Vec<String>,
    sources: Vec<SourceRow>,
}

struct SourceRow {
    label: &'static str,
    last_date: Option<String>,
    last_success_at: Option<String>,
    /// 最近一次失敗：時間與原因
    error: Option<(String, String)>,
}

async fn price_status(state: &AppState) -> Result<PriceStatus, AppError> {
    let mut sources = Vec::new();
    for source in Source::ALL {
        let s = db::prices::status(&state.pool, source.key()).await?;
        sources.push(SourceRow {
            label: source.label(),
            last_date: s.last_date,
            last_success_at: s.last_success_at.as_deref().map(short_time),
            error: s.last_error.map(|e| {
                (
                    s.last_attempt_at
                        .as_deref()
                        .map(short_time)
                        .unwrap_or_default(),
                    e,
                )
            }),
        });
    }
    Ok(PriceStatus {
        enabled: state.price_fetch,
        symbols: db::prices::tracked_symbols(&state.pool).await?,
        sources,
    })
}

/// `2026-12-10T07:00:05+08:00` → `2026-12-10 07:00`
fn short_time(iso: &str) -> String {
    iso.get(..16).unwrap_or(iso).replace('T', " ")
}

#[derive(Deserialize)]
pub struct DataQuery {
    imported: Option<String>,
    backup: Option<String>,
}

pub async fn page(
    State(state): State<AppState>,
    Query(q): Query<DataQuery>,
) -> Result<Response, AppError> {
    render(
        StatusCode::OK,
        &DataPage {
            imported: q.imported.is_some(),
            backup_file: q.backup.filter(|b| !b.is_empty()),
            errors: Vec::new(),
            prices: price_status(&state).await?,
            notify: notify_status(&state).await?,
        },
    )
}

async fn rejected(state: &AppState, errors: Vec<String>) -> Result<Response, AppError> {
    render(
        StatusCode::UNPROCESSABLE_ENTITY,
        &DataPage {
            imported: false,
            backup_file: None,
            errors,
            prices: price_status(state).await?,
            notify: notify_status(state).await?,
        },
    )
}

async fn current_backup(state: &AppState) -> Result<Backup, AppError> {
    let (accounts, snapshots) = db::backup::load_all(&state.pool).await?;
    Ok(Backup::from_data(
        &accounts,
        &snapshots,
        now_local().iso8601(),
    ))
}

fn attachment(content_type: &str, filename: String, body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        body,
    )
        .into_response()
}

fn to_json(backup: &Backup) -> Result<String, AppError> {
    serde_json::to_string_pretty(backup).map_err(|e| AppError::Io(std::io::Error::other(e)))
}

pub async fn export_json(State(state): State<AppState>) -> Result<Response, AppError> {
    let json = to_json(&current_backup(&state).await?)?;
    let filename = format!("asset-tracker-{}.json", now_local().compact_date());
    Ok(attachment(
        "application/json; charset=utf-8",
        filename,
        json,
    ))
}

pub async fn export_csv(State(state): State<AppState>) -> Result<Response, AppError> {
    let (accounts, snapshots) = db::backup::load_all(&state.pool).await?;
    let csv = export::to_csv(&accounts, &snapshots);
    let filename = format!("asset-tracker-{}.csv", now_local().compact_date());
    Ok(attachment("text/csv; charset=utf-8", filename, csv))
}

// ---------- 匯入 ----------

struct PreviewRow {
    month: String,
    assets: String,
    liabilities: String,
    net_worth: String,
}

#[derive(Template)]
#[template(path = "data/preview.html")]
struct PreviewPage {
    json: String,
    accounts: usize,
    closed: usize,
    rows: Vec<PreviewRow>,
    current_accounts: usize,
    current_snapshots: usize,
    error: Option<String>,
}

async fn preview(
    state: &AppState,
    json: String,
    valid: &ValidBackup,
    error: Option<String>,
    status: StatusCode,
) -> Result<Response, AppError> {
    let (accounts, snapshots) = db::backup::load_all(&state.pool).await?;
    let rows = valid
        .summaries()
        .into_iter()
        .map(|(month, s)| PreviewRow {
            month: month.to_string(),
            assets: format_amount(s.assets()),
            liabilities: format_amount(s.liabilities()),
            net_worth: format_amount(s.net_worth()),
        })
        .collect();
    let page = PreviewPage {
        json,
        accounts: valid.accounts.len(),
        closed: valid.accounts.iter().filter(|a| a.closed.is_some()).count(),
        rows,
        current_accounts: accounts.len(),
        current_snapshots: snapshots.len(),
        error,
    };
    render(status, &page)
}

/// 上傳備份檔：驗證後顯示預覽，尚未寫入。
pub async fn import(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
    let mut file = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::Validation(format!("上傳失敗：{e}")))?
    {
        if field.name() == Some("file") {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::Validation(format!("上傳失敗：{e}")))?;
            file = Some(bytes);
        }
    }
    let Some(bytes) = file.filter(|b| !b.is_empty()) else {
        return rejected(&state, vec!["請選擇要匯入的備份檔".into()]).await;
    };
    let Ok(json) = String::from_utf8(bytes.to_vec()) else {
        return rejected(
            &state,
            vec!["檔案不是 UTF-8 文字，請選擇由本程式匯出的 JSON 備份檔".into()],
        )
        .await;
    };
    match backup::parse(&json, current_month()) {
        Ok(valid) => preview(&state, json, &valid, None, StatusCode::OK).await,
        Err(errors) => rejected(&state, errors).await,
    }
}

#[derive(Deserialize)]
pub struct ConfirmForm {
    #[serde(default)]
    backup: String,
    #[serde(default)]
    confirm: Option<String>,
}

/// 確認匯入：先把目前資料備份成檔案，再以備份內容取代全部資料。
pub async fn confirm(
    State(state): State<AppState>,
    Form(form): Form<ConfirmForm>,
) -> Result<Response, AppError> {
    let valid = match backup::parse(&form.backup, current_month()) {
        Ok(v) => v,
        Err(errors) => return rejected(&state, errors).await,
    };
    if form.confirm.is_none() {
        let error = Some("請勾選確認後再匯入".to_string());
        return preview(
            &state,
            form.backup,
            &valid,
            error,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    }

    let mut backup_file = String::new();
    if let Some(prefix) = &state.backup_prefix {
        let path = format!("{}.backup-{}.json", prefix.display(), now_local().compact());
        tokio::fs::write(&path, to_json(&current_backup(&state).await?)?).await?;
        tracing::info!("匯入前已備份目前資料：{path}");
        backup_file = path;
    }

    db::backup::replace_all(&state.pool, &valid).await?;
    let mut target = url_query(&[("imported", "1"), ("backup", &backup_file)]);
    target.insert_str(0, "/data?");
    Ok(Redirect::to(&target).into_response())
}

/// 組查詢字串（百分比編碼）。
fn url_query(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| {
            let v: String = v
                .bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        (b as char).to_string()
                    }
                    _ => format!("%{b:02X}"),
                })
                .collect();
            format!("{k}={v}")
        })
        .collect::<Vec<_>>()
        .join("&")
}
