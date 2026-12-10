//! 帳戶管理：清單、新增、編輯、封存、取消封存、刪除、排序。

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Form;
use serde::Deserialize;

use super::{current_month, render};
use crate::db;
use crate::domain::account::{
    self, Account, AccountFacts, AccountInput, Category, Direction, Kind,
};
use crate::domain::debt::{rate_number, DebtInput};
use crate::domain::form::FieldErrors;
use crate::domain::money::format_amount;
use crate::error::AppError;
use crate::AppState;

// ---------- 清單 ----------

struct AccountRow {
    id: i64,
    name: String,
    symbol: Option<String>,
    institution: String,
    opened: String,
    first: bool,
    last: bool,
}

struct Group {
    code: &'static str,
    label: &'static str,
    accounts: Vec<AccountRow>,
}

struct Section {
    label: &'static str,
    groups: Vec<Group>,
}

struct ClosedRow {
    id: i64,
    name: String,
    category: &'static str,
    opened: String,
    closed: String,
}

#[derive(Template)]
#[template(path = "accounts/list.html")]
struct ListPage {
    sections: Vec<Section>,
    closed: Vec<ClosedRow>,
}

#[derive(Template)]
#[template(path = "partials/account_group.html")]
struct GroupPartial {
    group: Group,
}

/// 一個分類中未封存的帳戶（`accounts` 已依 sort_order 排序）。
fn group(category: Category, accounts: &[Account]) -> Group {
    let active: Vec<&Account> = accounts
        .iter()
        .filter(|a| a.category == category && !a.is_closed())
        .collect();
    let n = active.len();
    Group {
        code: category.code(),
        label: category.as_str(),
        accounts: active
            .into_iter()
            .enumerate()
            .map(|(i, a)| AccountRow {
                id: a.id,
                name: a.name.clone(),
                symbol: a.symbol.clone(),
                institution: a.institution.clone().unwrap_or_default(),
                opened: a.opened.to_string(),
                first: i == 0,
                last: i + 1 == n,
            })
            .collect(),
    }
}

pub async fn list(State(state): State<AppState>) -> Result<Response, AppError> {
    let accounts = db::accounts::list(&state.pool).await?;
    let sections = Kind::ALL
        .into_iter()
        .map(|kind| Section {
            label: kind.label(),
            groups: kind
                .categories()
                .iter()
                .map(|&c| group(c, &accounts))
                .collect(),
        })
        .collect();
    let mut closed: Vec<ClosedRow> = accounts
        .iter()
        .filter_map(|a| {
            a.closed.map(|c| ClosedRow {
                id: a.id,
                name: a.name.clone(),
                category: a.category.as_str(),
                opened: a.opened.to_string(),
                closed: c.to_string(),
            })
        })
        .collect();
    closed.sort_by(|a, b| a.name.cmp(&b.name));
    render(StatusCode::OK, &ListPage { sections, closed })
}

#[derive(Deserialize)]
pub struct MoveQuery {
    dir: String,
}

pub async fn move_account(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<MoveQuery>,
) -> Result<Response, AppError> {
    let direction =
        Direction::parse(&q.dir).ok_or_else(|| AppError::Validation("排序方向不合法".into()))?;
    let target = db::accounts::get(&state.pool, id)
        .await?
        .ok_or(AppError::NotFound)?;
    if target.is_closed() {
        return Err(AppError::Validation("已封存的帳戶不能排序".into()));
    }
    let accounts = db::accounts::list(&state.pool).await?;
    let ids: Vec<i64> = accounts
        .iter()
        .filter(|a| a.category == target.category && !a.is_closed())
        .map(|a| a.id)
        .collect();
    db::accounts::set_order(&state.pool, &account::reorder(&ids, id, direction)).await?;

    let accounts = db::accounts::list(&state.pool).await?;
    render(
        StatusCode::OK,
        &GroupPartial {
            group: group(target.category, &accounts),
        },
    )
}

// ---------- 新增／編輯表單 ----------

#[derive(Deserialize, Default)]
pub struct AccountForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    institution: String,
    #[serde(default)]
    opened: String,
    #[serde(default)]
    symbol: String,
    #[serde(default)]
    rate: String,
    #[serde(default)]
    payment: String,
    #[serde(default)]
    due_day: String,
}

impl AccountForm {
    fn input(&self) -> AccountInput<'_> {
        AccountInput {
            name: &self.name,
            category: &self.category,
            institution: &self.institution,
            opened: &self.opened,
            symbol: &self.symbol,
            debt: DebtInput {
                rate: &self.rate,
                payment: &self.payment,
                due_day: &self.due_day,
            },
        }
    }

    fn from_account(a: &Account) -> Self {
        Self {
            name: a.name.clone(),
            category: a.category.code().to_string(),
            institution: a.institution.clone().unwrap_or_default(),
            opened: a.opened.to_string(),
            symbol: a.symbol.clone().unwrap_or_default(),
            rate: a.debt.rate.map(rate_number).unwrap_or_default(),
            payment: a.debt.payment.map(format_amount).unwrap_or_default(),
            due_day: a.debt.due_day.map(|d| d.to_string()).unwrap_or_default(),
        }
    }
}

struct CategoryOption {
    code: &'static str,
    label: &'static str,
    selected: bool,
}

struct OptGroup {
    label: &'static str,
    options: Vec<CategoryOption>,
}

/// 分類選單；編輯時只列出同種類的分類。
fn category_options(kinds: &[Kind], selected: &str) -> Vec<OptGroup> {
    kinds
        .iter()
        .map(|&k| OptGroup {
            label: k.label(),
            options: k
                .categories()
                .iter()
                .map(|&c| CategoryOption {
                    code: c.code(),
                    label: c.as_str(),
                    selected: c.code() == selected,
                })
                .collect(),
        })
        .collect()
}

/// 編輯頁下方的封存／取消封存／刪除區塊。
struct Actions {
    id: i64,
    closed: Option<String>,
    close_value: String,
    close_error: Option<String>,
    reopen_blocked: Option<String>,
    entry_count: i64,
}

#[derive(Template)]
#[template(path = "accounts/form.html")]
struct FormPage {
    title: &'static str,
    action: String,
    form: AccountForm,
    errors: FieldErrors,
    kind_label: Option<&'static str>,
    groups: Vec<OptGroup>,
    institutions: Vec<String>,
    actions: Option<Actions>,
}

pub async fn new_form(State(state): State<AppState>) -> Result<Response, AppError> {
    let form = AccountForm {
        opened: current_month().to_string(),
        ..Default::default()
    };
    new_page(&state, form, FieldErrors::default(), StatusCode::OK).await
}

async fn new_page(
    state: &AppState,
    form: AccountForm,
    errors: FieldErrors,
    status: StatusCode,
) -> Result<Response, AppError> {
    let page = FormPage {
        title: "新增帳戶",
        action: "/accounts".into(),
        groups: category_options(&Kind::ALL, &form.category),
        form,
        errors,
        kind_label: None,
        institutions: db::accounts::institutions(&state.pool).await?,
        actions: None,
    };
    render(status, &page)
}

pub async fn create(
    State(state): State<AppState>,
    Form(form): Form<AccountForm>,
) -> Result<Response, AppError> {
    let name = account::normalize_name(&form.name);
    let facts = AccountFacts {
        name_taken: db::accounts::name_taken(&state.pool, &name, None).await?,
        first_entry: None,
        has_holdings: false,
    };
    match account::validate_new(&form.input(), facts) {
        Ok(fields) => {
            db::accounts::insert(&state.pool, &fields).await?;
            Ok(Redirect::to("/accounts").into_response())
        }
        Err(errors) => new_page(&state, form, errors, StatusCode::UNPROCESSABLE_ENTITY).await,
    }
}

async fn load(state: &AppState, id: i64) -> Result<Account, AppError> {
    db::accounts::get(&state.pool, id)
        .await?
        .ok_or(AppError::NotFound)
}

/// 編輯頁的可變部分，驗證失敗時沿用使用者輸入。
struct EditState {
    form: AccountForm,
    errors: FieldErrors,
    close_value: Option<String>,
    close_error: Option<String>,
}

async fn edit_page(
    state: &AppState,
    a: &Account,
    edit: EditState,
    status: StatusCode,
) -> Result<Response, AppError> {
    let (entry_count, _, last_entry) = db::accounts::entry_stats(&state.pool, a.id).await?;
    let reopen_blocked = if a.is_closed() {
        let latest = db::snapshots::latest_month(&state.pool).await?;
        account::check_reopen(a, latest).err()
    } else {
        None
    };
    let close_value = edit.close_value.unwrap_or_else(|| {
        account::default_close_month(a, current_month(), last_entry).to_string()
    });
    let page = FormPage {
        title: "編輯帳戶",
        action: format!("/accounts/{}", a.id),
        groups: category_options(&[a.kind()], &edit.form.category),
        form: edit.form,
        errors: edit.errors,
        kind_label: Some(a.kind().label()),
        institutions: db::accounts::institutions(&state.pool).await?,
        actions: Some(Actions {
            id: a.id,
            closed: a.closed.map(|c| c.to_string()),
            close_value,
            close_error: edit.close_error,
            reopen_blocked,
            entry_count,
        }),
    };
    render(status, &page)
}

pub async fn edit_form(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    let a = load(&state, id).await?;
    let edit = EditState {
        form: AccountForm::from_account(&a),
        errors: FieldErrors::default(),
        close_value: None,
        close_error: None,
    };
    edit_page(&state, &a, edit, StatusCode::OK).await
}

pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<AccountForm>,
) -> Result<Response, AppError> {
    let a = load(&state, id).await?;
    let name = account::normalize_name(&form.name);
    let (_, first_entry, _) = db::accounts::entry_stats(&state.pool, id).await?;
    let facts = AccountFacts {
        name_taken: db::accounts::name_taken(&state.pool, &name, Some(id)).await?,
        first_entry,
        has_holdings: db::accounts::has_holdings(&state.pool, id).await?,
    };
    match account::validate_edit(&a, &form.input(), facts) {
        Ok(fields) => {
            db::accounts::update(&state.pool, id, &fields).await?;
            Ok(Redirect::to("/accounts").into_response())
        }
        Err(errors) => {
            let edit = EditState {
                form,
                errors,
                close_value: None,
                close_error: None,
            };
            edit_page(&state, &a, edit, StatusCode::UNPROCESSABLE_ENTITY).await
        }
    }
}

// ---------- 封存／取消封存／刪除 ----------

#[derive(Deserialize)]
pub struct CloseForm {
    #[serde(default)]
    closed: String,
}

pub async fn close(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<CloseForm>,
) -> Result<Response, AppError> {
    let a = load(&state, id).await?;
    let (_, _, last_entry) = db::accounts::entry_stats(&state.pool, id).await?;
    match account::validate_close(&a, &form.closed, last_entry) {
        Ok(month) => {
            db::accounts::close(&state.pool, id, month).await?;
            Ok(Redirect::to("/accounts").into_response())
        }
        Err(errors) => {
            let edit = EditState {
                form: AccountForm::from_account(&a),
                close_error: errors.get("closed").map(str::to_string),
                errors: FieldErrors::default(),
                close_value: Some(form.closed),
            };
            edit_page(&state, &a, edit, StatusCode::UNPROCESSABLE_ENTITY).await
        }
    }
}

pub async fn reopen(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    let a = load(&state, id).await?;
    let latest = db::snapshots::latest_month(&state.pool).await?;
    account::check_reopen(&a, latest).map_err(AppError::Validation)?;
    db::accounts::reopen(&state.pool, id).await?;
    Ok(Redirect::to("/accounts").into_response())
}

pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    load(&state, id).await?;
    let (entry_count, _, _) = db::accounts::entry_stats(&state.pool, id).await?;
    account::check_delete(entry_count).map_err(AppError::Validation)?;
    db::accounts::delete(&state.pool, id).await?;
    Ok(Redirect::to("/accounts").into_response())
}
