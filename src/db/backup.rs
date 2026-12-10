//! 匯出時讀取全部資料、匯入時取代全部資料。

use sqlx::SqlitePool;

use crate::domain::account::Account;
use crate::domain::backup::{SnapshotData, ValidBackup};

/// 所有帳戶與快照（含金額）。
pub async fn load_all(pool: &SqlitePool) -> Result<(Vec<Account>, Vec<SnapshotData>), sqlx::Error> {
    let accounts = super::accounts::list(pool).await?;
    let mut snapshots = Vec::new();
    for s in super::snapshots::list(pool).await? {
        let mut entries: Vec<(i64, i64)> = super::snapshots::entries(pool, s.id)
            .await?
            .into_iter()
            .collect();
        entries.sort_unstable();
        snapshots.push(SnapshotData {
            month: s.month,
            note: s.note,
            entries,
            holdings: super::snapshots::holdings(pool, s.id).await?,
        });
    }
    Ok((accounts, snapshots))
}

/// 刪除全部資料並寫入備份內容，同一個交易：任何一步失敗都不會改動原資料。
pub async fn replace_all(pool: &SqlitePool, backup: &ValidBackup) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query!("DELETE FROM snapshot_holdings")
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM snapshot_entries")
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM snapshots")
        .execute(&mut *tx)
        .await?;
    // 繳款提醒以帳戶 id 防重複；匯入後 id 重新編號，舊紀錄不再適用
    sqlx::query!("DELETE FROM notifications_sent WHERE kind = 'due'")
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM accounts")
        .execute(&mut *tx)
        .await?;

    let mut ids = Vec::with_capacity(backup.accounts.len());
    for a in &backup.accounts {
        let kind = a.category.kind().as_str();
        let category = a.category.as_str();
        let status = if a.closed.is_some() {
            "closed"
        } else {
            "active"
        };
        let created_at = a.opened.first_day();
        let closed_at = a.closed.map(|c| c.first_day());
        let due_day = a.debt.due_day.map(i64::from);
        let id = sqlx::query_scalar!(
            "INSERT INTO accounts (name, kind, category, institution, status, sort_order, created_at, closed_at, symbol,
                                   interest_rate, monthly_payment, due_day)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
            a.name,
            kind,
            category,
            a.institution,
            status,
            a.sort_order,
            created_at,
            closed_at,
            a.symbol,
            a.debt.rate,
            a.debt.payment,
            due_day
        )
        .fetch_one(&mut *tx)
        .await?;
        ids.push(id);
    }

    for s in &backup.snapshots {
        let date = s.month.last_day();
        let snapshot_id = sqlx::query_scalar!(
            "INSERT INTO snapshots (date, note) VALUES (?, ?) RETURNING id",
            date,
            s.note
        )
        .fetch_one(&mut *tx)
        .await?;
        for &(i, amount) in &s.entries {
            let account_id = ids[i];
            sqlx::query!(
                "INSERT INTO snapshot_entries (snapshot_id, account_id, amount) VALUES (?, ?, ?)",
                snapshot_id,
                account_id,
                amount
            )
            .execute(&mut *tx)
            .await?;
        }
        for (i, h) in &s.holdings {
            let account_id = ids[*i];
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
    }
    tx.commit().await
}
