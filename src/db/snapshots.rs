//! snapshots 與 snapshot_entries 資料表。

use std::collections::HashMap;

use sqlx::SqlitePool;

use crate::domain::account::Category;
use crate::domain::holding::Holding;
use crate::domain::month::Month;
use crate::domain::snapshot::SnapshotDraft;

/// 一張快照的表頭（不含金額）。
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub id: i64,
    pub month: Month,
    pub note: Option<String>,
}

struct Row {
    id: i64,
    date: String,
    note: Option<String>,
}

impl TryFrom<Row> for Snapshot {
    type Error = sqlx::Error;

    fn try_from(r: Row) -> Result<Self, Self::Error> {
        let month = Month::from_date(&r.date).ok_or_else(|| {
            sqlx::Error::Decode(format!("快照 {} 的日期不合法：{}", r.id, r.date).into())
        })?;
        Ok(Snapshot {
            id: r.id,
            month,
            note: r.note,
        })
    }
}

/// 所有快照，新的在前。
pub async fn list(pool: &SqlitePool) -> Result<Vec<Snapshot>, sqlx::Error> {
    sqlx::query_as!(
        Row,
        "SELECT id, date, note FROM snapshots ORDER BY date DESC"
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(Snapshot::try_from)
    .collect()
}

/// 依月份找快照。
pub async fn find(pool: &SqlitePool, month: Month) -> Result<Option<Snapshot>, sqlx::Error> {
    let prefix = month.to_string();
    sqlx::query_as!(
        Row,
        "SELECT id, date, note FROM snapshots WHERE substr(date, 1, 7) = ?",
        prefix
    )
    .fetch_optional(pool)
    .await?
    .map(Snapshot::try_from)
    .transpose()
}

/// 最新一張快照的月份。
pub async fn latest_month(pool: &SqlitePool) -> Result<Option<Month>, sqlx::Error> {
    let date = sqlx::query_scalar!(r#"SELECT MAX(date) AS "date?: String" FROM snapshots"#)
        .fetch_one(pool)
        .await?;
    Ok(date.as_deref().and_then(Month::from_date))
}

/// 快照中的金額：帳戶 id → 金額。
pub async fn entries(
    pool: &SqlitePool,
    snapshot_id: i64,
) -> Result<HashMap<i64, i64>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT account_id, amount FROM snapshot_entries WHERE snapshot_id = ?",
        snapshot_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| (r.account_id, r.amount)).collect())
}

/// 快照中的持股：帳戶 id → 持股。
pub async fn holdings(
    pool: &SqlitePool,
    snapshot_id: i64,
) -> Result<HashMap<i64, Holding>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT account_id, quantity, cost FROM snapshot_holdings WHERE snapshot_id = ?",
        snapshot_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                r.account_id,
                Holding {
                    quantity: r.quantity,
                    cost: r.cost,
                },
            )
        })
        .collect())
}

/// 寫入金額與持股（持股的外鍵指向金額，須先寫金額）。
async fn insert_entries(
    tx: &mut sqlx::SqliteConnection,
    snapshot_id: i64,
    draft: &SnapshotDraft,
) -> Result<(), sqlx::Error> {
    for (account_id, amount) in &draft.amounts {
        sqlx::query!(
            "INSERT INTO snapshot_entries (snapshot_id, account_id, amount) VALUES (?, ?, ?)",
            snapshot_id,
            account_id,
            amount
        )
        .execute(&mut *tx)
        .await?;
    }
    for (account_id, h) in &draft.holdings {
        sqlx::query!(
            "INSERT INTO snapshot_holdings (snapshot_id, account_id, quantity, cost) VALUES (?, ?, ?, ?)",
            snapshot_id,
            account_id,
            h.quantity,
            h.cost
        )
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// 建立快照（日期存月底）與所有金額，同一個交易。
pub async fn create(
    pool: &SqlitePool,
    month: Month,
    draft: &SnapshotDraft,
) -> Result<i64, sqlx::Error> {
    let date = month.last_day();
    let mut tx = pool.begin().await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO snapshots (date, note) VALUES (?, ?) RETURNING id",
        date,
        draft.note
    )
    .fetch_one(&mut *tx)
    .await?;
    insert_entries(&mut tx, id, draft).await?;
    tx.commit().await?;
    Ok(id)
}

/// 以 draft 取代快照的備註與所有金額（沒填的帳戶即刪除其金額），同一個交易。
pub async fn update(pool: &SqlitePool, id: i64, draft: &SnapshotDraft) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query!("UPDATE snapshots SET note = ? WHERE id = ?", draft.note, id)
        .execute(&mut *tx)
        .await?;
    // 持股隨金額 cascade 刪除
    sqlx::query!("DELETE FROM snapshot_entries WHERE snapshot_id = ?", id)
        .execute(&mut *tx)
        .await?;
    insert_entries(&mut tx, id, draft).await?;
    tx.commit().await
}

/// 刪除快照，金額一併刪除（ON DELETE CASCADE）。
pub async fn delete(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM snapshots WHERE id = ?", id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 快照中每筆金額及其帳戶目前的分類，供 `domain::summary::Summary` 加總。
pub async fn categorized_entries(
    pool: &SqlitePool,
    snapshot_id: i64,
) -> Result<Vec<(Category, i64)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT a.category, e.amount
         FROM snapshot_entries e JOIN accounts a ON a.id = e.account_id
         WHERE e.snapshot_id = ?",
        snapshot_id
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            Category::parse(&r.category)
                .map(|c| (c, r.amount))
                .ok_or_else(|| sqlx::Error::Decode(format!("分類不合法：{}", r.category).into()))
        })
        .collect()
}

/// 所有快照的金額（月份, 分類以帳戶目前的分類為準, 金額）；彙總在 `domain::trend`。
pub async fn all_categorized_entries(
    pool: &SqlitePool,
) -> Result<Vec<(Month, Category, i64)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT s.date, a.category, e.amount
         FROM snapshot_entries e
         JOIN snapshots s ON s.id = e.snapshot_id
         JOIN accounts a ON a.id = e.account_id"
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            let month = Month::from_date(&r.date)
                .ok_or_else(|| sqlx::Error::Decode(format!("日期不合法：{}", r.date).into()))?;
            let category = Category::parse(&r.category)
                .ok_or_else(|| sqlx::Error::Decode(format!("分類不合法：{}", r.category).into()))?;
            Ok((month, category, r.amount))
        })
        .collect()
}

/// 一個帳戶在各快照的持股（月份, 持股）。
pub async fn account_holdings(
    pool: &SqlitePool,
    account_id: i64,
) -> Result<Vec<(Month, Holding)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT s.date, h.quantity, h.cost
         FROM snapshot_holdings h JOIN snapshots s ON s.id = h.snapshot_id
         WHERE h.account_id = ?
         ORDER BY s.date",
        account_id
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            Month::from_date(&r.date)
                .map(|m| {
                    (
                        m,
                        Holding {
                            quantity: r.quantity,
                            cost: r.cost,
                        },
                    )
                })
                .ok_or_else(|| sqlx::Error::Decode(format!("日期不合法：{}", r.date).into()))
        })
        .collect()
}

/// 一個帳戶在各快照的金額（月份, 金額）；歷史走勢在 `domain::history`。
pub async fn account_entries(
    pool: &SqlitePool,
    account_id: i64,
) -> Result<Vec<(Month, i64)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT s.date, e.amount
         FROM snapshot_entries e JOIN snapshots s ON s.id = e.snapshot_id
         WHERE e.account_id = ?
         ORDER BY s.date",
        account_id
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            Month::from_date(&r.date)
                .map(|m| (m, r.amount))
                .ok_or_else(|| sqlx::Error::Decode(format!("日期不合法：{}", r.date).into()))
        })
        .collect()
}
