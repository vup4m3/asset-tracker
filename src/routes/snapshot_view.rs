//! 快照檢視頁：版面對應原 Excel（左資產、右債務、底部合計）；首頁顯示最新一張。

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::snapshots::load;
use super::{render, Amount};
use crate::db;
use crate::db::snapshots::Snapshot;
use crate::domain::account::{Account, Category, Kind};
use crate::domain::allocation::{breakdown, Allocation};
use crate::domain::money::{format_amount, format_percent};
use crate::domain::month::Month;
use crate::domain::snapshot;
use crate::domain::summary::Summary;
use crate::error::AppError;
use crate::AppState;

struct Row {
    name: String,
    /// `None` = 未填
    amount: Option<Amount>,
}

struct CategoryBlock {
    label: &'static str,
    rows: Vec<Row>,
    subtotal: Amount,
}

struct Side {
    label: &'static str,
    blocks: Vec<CategoryBlock>,
}

/// 圓餅圖的一塊；同時是圖例與表格檢視的一列。
struct SliceView {
    label: String,
    /// 配色槽位：`1`～`8`，或 `other`（其他）；依實體固定，不依大小排名
    series: String,
    /// 原始金額，給圖表使用
    value: i64,
    amount: Amount,
    share: String,
}

struct SnapshotView {
    month: String,
    note: Option<String>,
    prev: Option<String>,
    next: Option<String>,
    unfilled: usize,
    sides: Vec<Side>,
    assets: Amount,
    liabilities: Amount,
    net_worth: Amount,
    debt_ratio: String,
    /// 資產配置卡片中的圓餅圖：依分類、投資部位
    donuts: Vec<DonutView>,
}

struct DonutView {
    title: &'static str,
    /// 表格 id，圖表由此讀取資料
    id: &'static str,
    /// 第一欄標題
    column: &'static str,
    slices: Vec<SliceView>,
    /// 金額為負、未畫進圖中的部分，例：`存款 -5,000`
    excluded: Vec<String>,
}

struct MonthLink {
    month: String,
    current: bool,
}

#[derive(Template)]
#[template(path = "snapshots/view.html")]
struct ViewPage {
    months: Vec<MonthLink>,
    view: Option<SnapshotView>,
}

async fn build(
    state: &AppState,
    snap: &Snapshot,
    all: &[Snapshot],
) -> Result<SnapshotView, AppError> {
    let accounts = db::accounts::list(&state.pool).await?;
    let entries = db::snapshots::entries(&state.pool, snap.id).await?;
    let summary =
        Summary::from_entries(db::snapshots::categorized_entries(&state.pool, snap.id).await?);
    let unfilled = snapshot::unfilled_accounts(snap.month, &accounts, &entries);
    let months: Vec<Month> = all.iter().map(|s| s.month).collect();

    // 有金額者與未填者，依分類、sort_order 排序
    let mut shown: Vec<&Account> = accounts
        .iter()
        .filter(|a| entries.contains_key(&a.id))
        .chain(unfilled.iter().copied())
        .collect();
    shown.sort_by_key(|a| (a.category.index(), a.sort_order, a.id));

    let sides = Kind::ALL
        .into_iter()
        .map(|kind| Side {
            label: kind.label(),
            blocks: kind
                .categories()
                .iter()
                .filter_map(|&c| block(c, &shown, &entries, &summary))
                .collect(),
        })
        .collect();

    let mut donuts = Vec::new();
    let allocation = Allocation::of_assets(&summary);
    if !allocation.slices.is_empty() {
        donuts.push(DonutView {
            title: "依分類",
            id: "allocation-table",
            column: "分類",
            slices: allocation
                .slices
                .iter()
                .map(|s| SliceView {
                    label: s.category.as_str().to_string(),
                    series: (s.category.index() + 1).to_string(),
                    value: s.amount,
                    amount: s.amount.into(),
                    share: format_percent(s.share, 1),
                })
                .collect(),
            excluded: allocation
                .excluded
                .iter()
                .map(|&(c, v)| format!("{} {}", c.as_str(), format_amount(v)))
                .collect(),
        });
    }
    // 投資部位：投資分類中有金額的帳戶，依顯示順序（未填者不列入）
    let positions = breakdown(
        shown
            .iter()
            .filter(|a| a.category == Category::Investment)
            .filter_map(|a| entries.get(&a.id).map(|&v| (a.name.clone(), v)))
            .collect(),
    );
    if positions.parts.len() >= 2 {
        donuts.push(DonutView {
            title: "投資部位",
            id: "positions-table",
            column: "帳戶",
            slices: positions
                .parts
                .into_iter()
                .map(|p| SliceView {
                    series: p
                        .series
                        .map_or_else(|| "other".to_string(), |n| n.to_string()),
                    value: p.amount,
                    amount: p.amount.into(),
                    share: format_percent(p.share, 1),
                    label: p.label,
                })
                .collect(),
            excluded: positions
                .excluded
                .iter()
                .map(|(name, v)| format!("{name} {}", format_amount(*v)))
                .collect(),
        });
    }

    Ok(SnapshotView {
        month: snap.month.to_string(),
        note: snap.note.clone(),
        prev: snapshot::reference_month(snap.month, &months).map(|m| m.to_string()),
        next: snapshot::next_month(snap.month, &months).map(|m| m.to_string()),
        unfilled: unfilled.len(),
        sides,
        assets: summary.assets().into(),
        liabilities: summary.liabilities().into(),
        net_worth: summary.net_worth().into(),
        debt_ratio: summary
            .debt_ratio()
            .map_or_else(|| "—".to_string(), |r| format_percent(r, 1)),
        donuts,
    })
}

/// 一個分類的區塊；沒有任何帳戶（含未填）的分類不顯示。
fn block(
    category: Category,
    shown: &[&Account],
    entries: &HashMap<i64, i64>,
    summary: &Summary,
) -> Option<CategoryBlock> {
    let rows: Vec<Row> = shown
        .iter()
        .filter(|a| a.category == category)
        .map(|a| Row {
            name: a.name.clone(),
            amount: entries.get(&a.id).map(|&v| v.into()),
        })
        .collect();
    (!rows.is_empty()).then(|| CategoryBlock {
        label: category.as_str(),
        rows,
        subtotal: summary.category(category).into(),
    })
}

fn month_links(all: &[Snapshot], current: Option<Month>) -> Vec<MonthLink> {
    all.iter()
        .map(|s| MonthLink {
            month: s.month.to_string(),
            current: Some(s.month) == current,
        })
        .collect()
}

/// 首頁：最新一張快照；沒有快照時顯示下一步提示。
pub async fn home(State(state): State<AppState>) -> Result<Response, AppError> {
    let all = db::snapshots::list(&state.pool).await?;
    let view = match all.first() {
        Some(latest) => Some(build(&state, latest, &all).await?),
        None => None,
    };
    let page = ViewPage {
        months: month_links(&all, all.first().map(|s| s.month)),
        view,
    };
    render(StatusCode::OK, &page)
}

pub async fn show(
    State(state): State<AppState>,
    Path(raw_month): Path<String>,
) -> Result<Response, AppError> {
    let snap = load(&state, &raw_month).await?;
    let all = db::snapshots::list(&state.pool).await?;
    let page = ViewPage {
        months: month_links(&all, Some(snap.month)),
        view: Some(build(&state, &snap, &all).await?),
    };
    render(StatusCode::OK, &page)
}
