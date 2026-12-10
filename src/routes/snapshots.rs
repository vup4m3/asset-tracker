//! 每月快照：新增、編輯、刪除。檢視頁見 `snapshot_view`。

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Form;
use serde::Deserialize;

use super::{current_month, render};
use crate::db;
use crate::db::snapshots::Snapshot;
use crate::domain::account::Account;
use crate::domain::form::FieldErrors;
use crate::domain::holding::{parse_non_negative, Holding, Unit};
use crate::domain::money::format_amount;
use crate::domain::month::Month;
use crate::domain::price::{format_price, market_value};
use crate::domain::snapshot::{self, EntryInput, FormRow, Mode};
use crate::error::AppError;
use crate::AppState;

// ---------- 表單共用 ----------

struct EntryRow {
    name: String,
    field: String,
    value: String,
    reference: Option<String>,
    unfilled: bool,
    error: Option<String>,
    /// 有標的的帳戶：股數與投入成本兩格
    holding: Option<HoldingFields>,
}

/// 持股的一格（股數或投入成本）。
struct HoldingInput {
    field: String,
    value: String,
    reference: Option<String>,
    error: Option<String>,
}

struct HoldingFields {
    account_id: i64,
    /// 數量欄位的名稱：股數／數量（sats）
    quantity_label: &'static str,
    symbol: String,
    quantity: HoldingInput,
    cost: HoldingInput,
    /// 「填入市值」：該月有收盤價時才有
    market: Option<MarketCell>,
}

/// 「填入市值」那一格。
pub(super) enum MarketCell {
    /// 股數 × 收盤價，按下後填入金額欄
    Button {
        target: String,
        value: String,
        detail: String,
    },
    /// 還沒有股數
    Hint(String),
}

/// 依股數輸入與該月最晚一天的收盤價，組出「填入市值」；該月沒有收盤價時為 `None`。
pub(super) fn market_cell(
    unit: Unit,
    account_id: i64,
    quantity_raw: &str,
    price: Option<&(String, i64)>,
) -> Option<MarketCell> {
    let (date, price) = price?;
    let word = match unit {
        Unit::Shares => "收盤",
        Unit::Sats => "價格",
    };
    let quote = format!("{date} {word} {}", format_price(unit, *price));
    Some(match parse_non_negative(quantity_raw) {
        Ok(Some(q)) => match market_value(unit, q, *price) {
            Some(v) => MarketCell::Button {
                target: snapshot::field_name(account_id),
                value: format_amount(v),
                detail: format!("{} {} × {quote}", format_amount(q), unit.suffix()),
            },
            None => MarketCell::Hint(format!("{}過大，無法計算市值", unit.noun())),
        },
        _ => MarketCell::Hint(format!("填入{}後可依 {quote} 填入市值", unit.noun())),
    })
}

struct EntryGroup {
    label: &'static str,
    rows: Vec<EntryRow>,
}

/// 表單中隨月份變動的部分（htmx 換月份時整塊替換）。
#[derive(Default)]
struct Fields {
    /// 快照月份 `YYYY-MM`（「填入市值」查價用）
    month: String,
    /// 無法填寫時的說明（月份不合法、已有快照、沒有存續帳戶）
    notice: Option<String>,
    /// 已有快照時，前往編輯的連結
    existing_link: Option<String>,
    reference: Option<String>,
    require_all: bool,
    groups: Vec<EntryGroup>,
    note: String,
    errors: FieldErrors,
    /// 「取消」連結
    cancel: String,
}

impl Fields {
    fn blocked(notice: impl Into<String>) -> Self {
        Self {
            notice: Some(notice.into()),
            ..Default::default()
        }
    }
}

/// 組表單所需的資料。
struct Context {
    accounts: Vec<Account>,
    /// 本快照已有的金額與持股（新增時為空）
    existing: HashMap<i64, i64>,
    existing_holdings: HashMap<i64, Holding>,
    reference: Option<Reference>,
    /// 該月份內最晚一天的收盤價：代號 → (日期, 價格)
    prices: HashMap<String, (String, i64)>,
}

/// 上月快照的金額與持股。
struct Reference {
    month: Month,
    amounts: HashMap<i64, i64>,
    holdings: HashMap<i64, Holding>,
}

impl Context {
    async fn load(
        state: &AppState,
        month: Month,
        snapshot: Option<&Snapshot>,
    ) -> Result<Self, AppError> {
        let accounts = db::accounts::list(&state.pool).await?;
        let (existing, existing_holdings) = match snapshot {
            Some(s) => (
                db::snapshots::entries(&state.pool, s.id).await?,
                db::snapshots::holdings(&state.pool, s.id).await?,
            ),
            None => (HashMap::new(), HashMap::new()),
        };
        let all = db::snapshots::list(&state.pool).await?;
        let months: Vec<Month> = all.iter().map(|s| s.month).collect();
        let reference = match snapshot::reference_month(month, &months)
            .and_then(|m| all.iter().find(|s| s.month == m))
        {
            Some(r) => Some(Reference {
                month: r.month,
                amounts: db::snapshots::entries(&state.pool, r.id).await?,
                holdings: db::snapshots::holdings(&state.pool, r.id).await?,
            }),
            None => None,
        };
        Ok(Self {
            accounts,
            existing,
            existing_holdings,
            reference,
            prices: db::prices::latest_in_month(&state.pool, month).await?,
        })
    }

    fn rows(&self, month: Month) -> Vec<&Account> {
        snapshot::form_accounts(month, &self.accounts, |id| self.existing.contains_key(&id))
    }

    fn form_rows(&self, month: Month) -> Vec<FormRow> {
        self.rows(month)
            .iter()
            .map(|a| FormRow {
                id: a.id,
                unit: a.symbol.as_ref().and_then(|_| Unit::of(a.category)),
            })
            .collect()
    }

    /// 已有金額與持股，作為編輯表單的初始值。
    fn existing_values(&self) -> HashMap<i64, EntryInput> {
        let mut values: HashMap<i64, EntryInput> = self
            .existing
            .iter()
            .map(|(&id, &v)| {
                (
                    id,
                    EntryInput {
                        amount: format_amount(v),
                        ..Default::default()
                    },
                )
            })
            .collect();
        for (&id, h) in &self.existing_holdings {
            let v = values.entry(id).or_default();
            v.quantity = format_amount(h.quantity);
            v.cost = format_amount(h.cost);
        }
        values
    }

    fn fields(
        &self,
        month: Month,
        mode: Mode,
        values: &HashMap<i64, EntryInput>,
        note: String,
        errors: FieldErrors,
    ) -> Fields {
        let mut groups: Vec<EntryGroup> = Vec::new();
        let empty = EntryInput::default();
        for a in self.rows(month) {
            let field = snapshot::field_name(a.id);
            let value = values.get(&a.id).unwrap_or(&empty);
            let reference_holding = self.reference.as_ref().and_then(|r| r.holdings.get(&a.id));
            let input = |field: String, value: &str, reference: Option<i64>| HoldingInput {
                error: errors.get(&field).map(str::to_string),
                field,
                value: value.to_string(),
                reference: reference.map(format_amount),
            };
            let row = EntryRow {
                name: a.name.clone(),
                value: value.amount.clone(),
                reference: self
                    .reference
                    .as_ref()
                    .and_then(|r| r.amounts.get(&a.id))
                    .map(|&v| format_amount(v)),
                unfilled: mode == Mode::Edit && !self.existing.contains_key(&a.id),
                error: errors.get(&field).map(str::to_string),
                field,
                holding: a
                    .symbol
                    .as_ref()
                    .zip(Unit::of(a.category))
                    .map(|(symbol, unit)| HoldingFields {
                        account_id: a.id,
                        quantity_label: unit.label(),
                        market: market_cell(unit, a.id, &value.quantity, self.prices.get(symbol)),
                        symbol: symbol.clone(),
                        quantity: input(
                            snapshot::quantity_field(a.id),
                            &value.quantity,
                            reference_holding.map(|h| h.quantity),
                        ),
                        cost: input(
                            snapshot::cost_field(a.id),
                            &value.cost,
                            reference_holding.map(|h| h.cost),
                        ),
                    }),
            };
            let label = a.category.as_str();
            match groups.last_mut() {
                Some(g) if g.label == label => g.rows.push(row),
                _ => groups.push(EntryGroup {
                    label,
                    rows: vec![row],
                }),
            }
        }
        Fields {
            month: month.to_string(),
            notice: None,
            existing_link: None,
            reference: self.reference.as_ref().map(|r| r.month.to_string()),
            require_all: mode == Mode::New,
            groups,
            note,
            errors,
            cancel: String::new(),
        }
    }
}

/// 表單送出的內容。
#[derive(Default)]
struct Submitted {
    month: String,
    note: String,
    inputs: HashMap<i64, EntryInput>,
}

impl Submitted {
    fn from_pairs(pairs: Vec<(String, String)>) -> Self {
        let mut s = Self::default();
        for (key, value) in pairs {
            match key.as_str() {
                "month" => s.month = value,
                "note" => s.note = value,
                _ => {
                    if let Some((field, id)) = snapshot::parse_field_name(&key) {
                        s.inputs.entry(id).or_default().set(field, value);
                    }
                }
            }
        }
        s
    }
}

// ---------- 新增 ----------

#[derive(Template)]
#[template(path = "snapshots/new.html")]
struct NewPage {
    month_value: String,
    max_month: String,
    fields: Fields,
}

#[derive(Template)]
#[template(path = "partials/snapshot_fields.html")]
struct FieldsPartial {
    fields: Fields,
}

enum NewTarget {
    Ready {
        month: Month,
        ctx: Context,
        rows: Vec<FormRow>,
    },
    Blocked(Fields),
}

/// 判斷該月份能否新增快照。
async fn new_target(state: &AppState, raw_month: &str) -> Result<NewTarget, AppError> {
    let month = match snapshot::validate_month(raw_month, current_month()) {
        Ok(m) => m,
        Err(e) => return Ok(NewTarget::Blocked(Fields::blocked(e))),
    };
    if db::snapshots::find(&state.pool, month).await?.is_some() {
        let mut f = Fields::blocked(format!("{month} 已有快照。"));
        f.existing_link = Some(format!("/snapshots/{month}/edit"));
        return Ok(NewTarget::Blocked(f));
    }
    let ctx = Context::load(state, month, None).await?;
    let rows = ctx.form_rows(month);
    if rows.is_empty() {
        return Ok(NewTarget::Blocked(Fields::blocked(format!(
            "{month} 沒有存續的帳戶，請先到帳戶頁新增帳戶或調整開立月份。"
        ))));
    }
    Ok(NewTarget::Ready { month, ctx, rows })
}

fn new_page(
    month_value: String,
    mut fields: Fields,
    status: StatusCode,
) -> Result<Response, AppError> {
    fields.cancel = "/".into();
    let page = NewPage {
        month_value,
        max_month: current_month().to_string(),
        fields,
    };
    render(status, &page)
}

#[derive(Deserialize)]
pub struct NewQuery {
    month: Option<String>,
}

pub async fn new_form(
    State(state): State<AppState>,
    Query(q): Query<NewQuery>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let raw = q.month.unwrap_or_else(|| current_month().to_string());
    let mut fields = match new_target(&state, &raw).await? {
        NewTarget::Ready { month, ctx, .. } => ctx.fields(
            month,
            Mode::New,
            &HashMap::new(),
            String::new(),
            FieldErrors::default(),
        ),
        NewTarget::Blocked(f) => f,
    };
    if headers.contains_key("hx-request") {
        fields.cancel = "/".into();
        render(StatusCode::OK, &FieldsPartial { fields })
    } else {
        new_page(raw, fields, StatusCode::OK)
    }
}

pub async fn create(
    State(state): State<AppState>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Result<Response, AppError> {
    let s = Submitted::from_pairs(pairs);
    let (month, ctx, rows) = match new_target(&state, &s.month).await? {
        NewTarget::Ready { month, ctx, rows } => (month, ctx, rows),
        NewTarget::Blocked(f) => return new_page(s.month, f, StatusCode::UNPROCESSABLE_ENTITY),
    };
    match snapshot::validate_entries(Mode::New, &rows, &s.inputs, &s.note) {
        Ok(draft) => {
            db::snapshots::create(&state.pool, month, &draft).await?;
            Ok(Redirect::to(&format!("/snapshots/{month}")).into_response())
        }
        Err(errors) => {
            let fields = ctx.fields(month, Mode::New, &s.inputs, s.note, errors);
            new_page(s.month, fields, StatusCode::UNPROCESSABLE_ENTITY)
        }
    }
}

// ---------- 編輯／刪除 ----------

#[derive(Template)]
#[template(path = "snapshots/edit.html")]
struct EditPage {
    month: String,
    fields: Fields,
}

fn edit_page(month: Month, mut fields: Fields, status: StatusCode) -> Result<Response, AppError> {
    fields.cancel = format!("/snapshots/{month}");
    let page = EditPage {
        month: month.to_string(),
        fields,
    };
    render(status, &page)
}

pub(super) async fn load(state: &AppState, raw_month: &str) -> Result<Snapshot, AppError> {
    let month = Month::parse(raw_month).ok_or(AppError::NotFound)?;
    db::snapshots::find(&state.pool, month)
        .await?
        .ok_or(AppError::NotFound)
}

pub async fn edit_form(
    State(state): State<AppState>,
    Path(raw_month): Path<String>,
) -> Result<Response, AppError> {
    let snap = load(&state, &raw_month).await?;
    let ctx = Context::load(&state, snap.month, Some(&snap)).await?;
    let fields = ctx.fields(
        snap.month,
        Mode::Edit,
        &ctx.existing_values(),
        snap.note.unwrap_or_default(),
        FieldErrors::default(),
    );
    edit_page(snap.month, fields, StatusCode::OK)
}

pub async fn update(
    State(state): State<AppState>,
    Path(raw_month): Path<String>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Result<Response, AppError> {
    let snap = load(&state, &raw_month).await?;
    let s = Submitted::from_pairs(pairs);
    let ctx = Context::load(&state, snap.month, Some(&snap)).await?;
    let rows = ctx.form_rows(snap.month);
    match snapshot::validate_entries(Mode::Edit, &rows, &s.inputs, &s.note) {
        Ok(draft) => {
            db::snapshots::update(&state.pool, snap.id, &draft).await?;
            Ok(Redirect::to(&format!("/snapshots/{}", snap.month)).into_response())
        }
        Err(errors) => {
            let fields = ctx.fields(snap.month, Mode::Edit, &s.inputs, s.note, errors);
            edit_page(snap.month, fields, StatusCode::UNPROCESSABLE_ENTITY)
        }
    }
}

pub async fn delete(
    State(state): State<AppState>,
    Path(raw_month): Path<String>,
) -> Result<Response, AppError> {
    let snap = load(&state, &raw_month).await?;
    db::snapshots::delete(&state.pool, snap.id).await?;
    Ok(Redirect::to("/").into_response())
}

// ---------- 填入市值（htmx） ----------

#[derive(Template)]
#[template(
    source = r#"{% if let Some(m) = cell %}{% include "partials/market_cell.html" %}{% endif %}"#,
    ext = "html"
)]
struct MarketPartial {
    cell: Option<MarketCell>,
}

/// 股數改變時重算「填入市值」：`?account=ID&month=YYYY-MM&quantity-ID=…`。
pub async fn market_value_cell(
    State(state): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let id: i64 = q
        .get("account")
        .and_then(|v| v.parse().ok())
        .ok_or(AppError::NotFound)?;
    let month = q
        .get("month")
        .and_then(|m| Month::parse(m))
        .ok_or(AppError::NotFound)?;
    let account = db::accounts::get(&state.pool, id)
        .await?
        .ok_or(AppError::NotFound)?;
    let prices = db::prices::latest_in_month(&state.pool, month).await?;
    let quantity = q
        .get(&snapshot::quantity_field(id))
        .map(String::as_str)
        .unwrap_or("");
    let cell = account
        .symbol
        .as_ref()
        .zip(Unit::of(account.category))
        .and_then(|(s, unit)| market_cell(unit, id, quantity, prices.get(s)));
    render(StatusCode::OK, &MarketPartial { cell })
}
