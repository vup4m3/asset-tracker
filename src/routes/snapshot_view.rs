//! 快照檢視頁：版面對應原 Excel（左資產、右債務、底部合計）；首頁顯示最新一張。

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::snapshots::load;
use super::{current_month, now_local, render, Amount};
use crate::db;
use crate::db::snapshots::Snapshot;
use crate::domain::account::{Account, Category, Kind};
use crate::domain::allocation::{breakdown, Allocation};
use crate::domain::change::{account_change, largest_changes, AccountChange, Comparison};
use crate::domain::debt::{describe_days, due_reminders};
use crate::domain::holding::{summarize_flows, Holding};
use crate::domain::money::{format_amount, format_percent, format_points};
use crate::domain::month::Month;
use crate::domain::snapshot;
use crate::domain::summary::Summary;
use crate::error::AppError;
use crate::AppState;

/// 金額欄：金額，或說明沒有金額的原因。
enum AmountCell {
    Amount(Amount),
    /// 「未填」或「未列入」
    Badge(&'static str),
}

/// 「較上月」欄；`None` = 沒有上月快照，不顯示此欄。
enum ChangeCell {
    Delta(Amount),
    /// 本月有金額、上月快照沒有
    New,
    /// 上月快照有金額、本月沒有：顯示上月金額
    Previous(String),
    /// 兩張都沒有金額（本月未填、上月快照也沒有）
    Blank,
}

struct Row {
    id: i64,
    name: String,
    amount: AmountCell,
    change: Option<ChangeCell>,
}

struct CategoryBlock {
    label: &'static str,
    rows: Vec<Row>,
    subtotal: Amount,
    subtotal_change: Option<Amount>,
    /// 有標的的帳戶：與上月快照相比的實際投入與市值變動
    flow: Option<FlowView>,
}

struct FlowView {
    /// 上月快照的月份
    month: String,
    invested: Amount,
    market: Amount,
    /// 缺金額或持股、未計入的帳戶數
    excluded: usize,
}

/// 與上月快照相比的合計差異。
struct TotalsChange {
    /// 上月快照的月份
    month: String,
    net_worth: Amount,
    assets: Amount,
    liabilities: Amount,
    /// 負債比相差幾個百分點；任一張為「—」時為 `None`
    debt_ratio: Option<String>,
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

/// 主要變動的一列。
struct Mover {
    id: i64,
    name: String,
    category: &'static str,
    change: Amount,
}

/// 「主要變動」卡片列出的帳戶數。
const MOVERS: usize = 5;

struct SnapshotView {
    month: String,
    note: Option<String>,
    /// 上月快照的月份；差異都是與它相比
    prev: Option<String>,
    next: Option<String>,
    unfilled: usize,
    totals_change: Option<TotalsChange>,
    /// 與上月快照相比，差額最大的帳戶
    movers: Vec<Mover>,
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
    /// 首頁：本月（台北時間）還沒有快照時為本月，提示新增
    pending: Option<String>,
    /// 首頁：繳款日前 3 天到當天的債務帳戶
    dues: Vec<DueNotice>,
}

struct DueNotice {
    id: i64,
    name: String,
    date: String,
    when: String,
}

async fn build(
    state: &AppState,
    snap: &Snapshot,
    all: &[Snapshot],
) -> Result<SnapshotView, AppError> {
    let accounts = db::accounts::list(&state.pool).await?;
    let entries = db::snapshots::entries(&state.pool, snap.id).await?;
    let holdings = db::snapshots::holdings(&state.pool, snap.id).await?;
    let summary =
        Summary::from_entries(db::snapshots::categorized_entries(&state.pool, snap.id).await?);
    let unfilled = snapshot::unfilled_accounts(snap.month, &accounts, &entries);
    let months: Vec<Month> = all.iter().map(|s| s.month).collect();
    let prev_month = snapshot::reference_month(snap.month, &months);
    let previous = match prev_month.and_then(|m| all.iter().find(|s| s.month == m)) {
        Some(p) => Some(Previous {
            month: p.month,
            entries: db::snapshots::entries(&state.pool, p.id).await?,
            holdings: db::snapshots::holdings(&state.pool, p.id).await?,
            summary: Summary::from_entries(
                db::snapshots::categorized_entries(&state.pool, p.id).await?,
            ),
        }),
        None => None,
    };

    // 有金額者、未填者，以及上月快照有金額、本月未列入者；依分類、sort_order 排序
    let mut shown: Vec<&Account> = accounts
        .iter()
        .filter(|a| {
            entries.contains_key(&a.id)
                || previous
                    .as_ref()
                    .is_some_and(|p| p.entries.contains_key(&a.id))
        })
        .chain(unfilled.iter().copied().filter(|a| {
            !previous
                .as_ref()
                .is_some_and(|p| p.entries.contains_key(&a.id))
        }))
        .collect();
    shown.sort_by_key(|a| (a.category.index(), a.sort_order, a.id));
    let unfilled_ids: Vec<i64> = unfilled.iter().map(|a| a.id).collect();
    let comparison = previous.as_ref().map(|p| Comparison {
        current: summary,
        previous: p.summary,
    });
    let movers = match &previous {
        Some(p) => largest_changes(
            shown.iter().filter_map(|&a| {
                match account_change(entries.get(&a.id).copied(), p.entries.get(&a.id).copied()) {
                    Some(AccountChange::Delta(d)) => Some((a, d)),
                    _ => None,
                }
            }),
            MOVERS,
        )
        .into_iter()
        .map(|(a, d)| Mover {
            id: a.id,
            name: a.name.clone(),
            category: a.category.as_str(),
            change: Amount::signed(d),
        })
        .collect(),
        None => Vec::new(),
    };
    let ctx = BlockContext {
        shown: &shown,
        entries: &entries,
        holdings: &holdings,
        unfilled: &unfilled_ids,
        summary: &summary,
        previous: previous.as_ref(),
        comparison: comparison.as_ref(),
    };

    let sides = Kind::ALL
        .into_iter()
        .map(|kind| Side {
            label: kind.label(),
            blocks: kind
                .categories()
                .iter()
                .filter_map(|&c| block(c, &ctx))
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
        prev: prev_month.map(|m| m.to_string()),
        next: snapshot::next_month(snap.month, &months).map(|m| m.to_string()),
        unfilled: unfilled.len(),
        movers,
        totals_change: comparison.zip(prev_month).map(|(c, m)| TotalsChange {
            month: m.to_string(),
            net_worth: Amount::signed(c.net_worth()),
            assets: Amount::signed(c.assets()),
            liabilities: Amount::signed(c.liabilities()),
            debt_ratio: c
                .debt_ratio()
                .map(|r| format_points(r.current, r.previous, 1)),
        }),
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

/// 上月快照的金額與彙總。
struct Previous {
    month: Month,
    entries: HashMap<i64, i64>,
    holdings: HashMap<i64, Holding>,
    summary: Summary,
}

struct BlockContext<'a> {
    shown: &'a [&'a Account],
    entries: &'a HashMap<i64, i64>,
    holdings: &'a HashMap<i64, Holding>,
    unfilled: &'a [i64],
    summary: &'a Summary,
    previous: Option<&'a Previous>,
    comparison: Option<&'a Comparison>,
}

/// 一個分類的區塊；沒有任何帳戶（含未填、本月未列入）的分類不顯示。
fn block(category: Category, ctx: &BlockContext) -> Option<CategoryBlock> {
    let rows: Vec<Row> = ctx
        .shown
        .iter()
        .filter(|a| a.category == category)
        .map(|a| {
            let current = ctx.entries.get(&a.id).copied();
            let amount = match current {
                Some(v) => AmountCell::Amount(v.into()),
                None if ctx.unfilled.contains(&a.id) => AmountCell::Badge("未填"),
                None => AmountCell::Badge("未列入"),
            };
            let change = ctx.previous.map(|p| {
                match account_change(current, p.entries.get(&a.id).copied()) {
                    Some(AccountChange::Delta(d)) => ChangeCell::Delta(Amount::signed(d)),
                    Some(AccountChange::New) => ChangeCell::New,
                    Some(AccountChange::Missing { previous }) => {
                        ChangeCell::Previous(format_amount(previous))
                    }
                    None => ChangeCell::Blank,
                }
            });
            Row {
                id: a.id,
                name: a.name.clone(),
                amount,
                change,
            }
        })
        .collect();
    let flow = ctx.previous.and_then(|p| {
        let position = |entries: &HashMap<i64, i64>, holdings: &HashMap<i64, Holding>, id| {
            entries.get(&id).copied().zip(holdings.get(&id).copied())
        };
        let s = summarize_flows(
            ctx.shown
                .iter()
                .filter(|a| a.category == category && a.symbol.is_some())
                .map(|a| {
                    (
                        position(ctx.entries, ctx.holdings, a.id),
                        position(&p.entries, &p.holdings, a.id),
                    )
                }),
        );
        (s.counted + s.excluded > 0).then(|| FlowView {
            month: p.month.to_string(),
            invested: Amount::signed(s.flow.invested),
            market: Amount::signed(s.flow.market),
            excluded: s.excluded,
        })
    });
    (!rows.is_empty()).then(|| CategoryBlock {
        label: category.as_str(),
        rows,
        subtotal: ctx.summary.category(category).into(),
        subtotal_change: ctx.comparison.map(|c| Amount::signed(c.category(category))),
        flow,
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
    let current = current_month();
    let now = now_local();
    let accounts = db::accounts::list(&state.pool).await?;
    // 同一個時間點取月份與日，避免跨午夜不一致
    let today = Month::new(now.year, now.month).unwrap_or(current);
    let dues = due_reminders(&accounts, (today, now.day))
        .into_iter()
        .map(|r| DueNotice {
            id: r.account_id,
            name: r.name,
            date: r.date,
            when: describe_days(r.days),
        })
        .collect();
    let page = ViewPage {
        dues,
        months: month_links(&all, all.first().map(|s| s.month)),
        pending: (!all.is_empty() && !all.iter().any(|s| s.month == current))
            .then(|| current.to_string()),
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
        pending: None,
        dues: Vec::new(),
    };
    render(StatusCode::OK, &page)
}
