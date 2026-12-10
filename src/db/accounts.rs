//! accounts 資料表。

use sqlx::SqlitePool;

use crate::domain::account::{Account, AccountFields, Category};
use crate::domain::debt::DebtTerms;
use crate::domain::month::Month;

struct Row {
    id: i64,
    name: String,
    category: String,
    institution: Option<String>,
    sort_order: i64,
    created_at: String,
    closed_at: Option<String>,
    symbol: Option<String>,
    interest_rate: Option<i64>,
    monthly_payment: Option<i64>,
    due_day: Option<i64>,
}

fn corrupt(what: String) -> sqlx::Error {
    sqlx::Error::Decode(what.into())
}

impl TryFrom<Row> for Account {
    type Error = sqlx::Error;

    fn try_from(r: Row) -> Result<Self, Self::Error> {
        let category = Category::parse(&r.category)
            .ok_or_else(|| corrupt(format!("帳戶 {} 的分類不合法：{}", r.id, r.category)))?;
        let opened = Month::from_date(&r.created_at)
            .ok_or_else(|| corrupt(format!("帳戶 {} 的開立月份不合法：{}", r.id, r.created_at)))?;
        let closed = r
            .closed_at
            .map(|c| {
                Month::from_date(&c)
                    .ok_or_else(|| corrupt(format!("帳戶 {} 的封存月份不合法：{c}", r.id)))
            })
            .transpose()?;
        Ok(Account {
            id: r.id,
            name: r.name,
            category,
            institution: r.institution,
            opened,
            closed,
            sort_order: r.sort_order,
            symbol: r.symbol,
            debt: DebtTerms {
                rate: r.interest_rate,
                payment: r.monthly_payment,
                due_day: r.due_day.and_then(|d| u32::try_from(d).ok()),
            },
        })
    }
}

/// 所有帳戶，依 sort_order、id 排序。
pub async fn list(pool: &SqlitePool) -> Result<Vec<Account>, sqlx::Error> {
    sqlx::query_as!(
        Row,
        "SELECT id, name, category, institution, sort_order, created_at, closed_at, symbol,
                interest_rate, monthly_payment, due_day
         FROM accounts ORDER BY sort_order, id"
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(Account::try_from)
    .collect()
}

pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as!(
        Row,
        "SELECT id, name, category, institution, sort_order, created_at, closed_at, symbol,
                interest_rate, monthly_payment, due_day
         FROM accounts WHERE id = ?",
        id
    )
    .fetch_optional(pool)
    .await?
    .map(Account::try_from)
    .transpose()
}

/// 是否已有同名帳戶（含已封存），`exclude` 為編輯中的帳戶自己。
pub async fn name_taken(
    pool: &SqlitePool,
    name: &str,
    exclude: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let exclude = exclude.unwrap_or(-1);
    let taken = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM accounts WHERE name = ? AND id != ?) AS "taken!: bool""#,
        name,
        exclude
    )
    .fetch_one(pool)
    .await?;
    Ok(taken)
}

/// 用過的機構名稱，供輸入提示。
pub async fn institutions(pool: &SqlitePool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT institution AS "institution!" FROM accounts
           WHERE institution IS NOT NULL ORDER BY institution"#
    )
    .fetch_all(pool)
    .await
}

/// 新增帳戶，排在該分類最後。
pub async fn insert(pool: &SqlitePool, f: &AccountFields) -> Result<i64, sqlx::Error> {
    let kind = f.category.kind().as_str();
    let category = f.category.as_str();
    let created_at = f.opened.first_day();
    let due_day = f.debt.due_day.map(i64::from);
    let id = sqlx::query_scalar!(
        "INSERT INTO accounts (name, kind, category, institution, sort_order, created_at, symbol,
                               interest_rate, monthly_payment, due_day)
         VALUES (?1, ?2, ?3, ?4,
                 (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM accounts WHERE category = ?3),
                 ?5, ?6, ?7, ?8, ?9)
         RETURNING id",
        f.name,
        kind,
        category,
        f.institution,
        created_at,
        f.symbol,
        f.debt.rate,
        f.debt.payment,
        due_day
    )
    .fetch_one(pool)
    .await?;
    Ok(id)
}

/// 更新帳戶欄位；分類有變時移到新分類最後。
pub async fn update(pool: &SqlitePool, id: i64, f: &AccountFields) -> Result<(), sqlx::Error> {
    let category = f.category.as_str();
    let created_at = f.opened.first_day();
    let due_day = f.debt.due_day.map(i64::from);
    sqlx::query!(
        "UPDATE accounts SET
             name = ?2,
             institution = ?3,
             created_at = ?4,
             symbol = ?6,
             interest_rate = ?7,
             monthly_payment = ?8,
             due_day = ?9,
             sort_order = CASE WHEN category = ?5 THEN sort_order
                 ELSE (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM accounts WHERE category = ?5) END,
             category = ?5
         WHERE id = ?1",
        id,
        f.name,
        f.institution,
        created_at,
        category,
        f.symbol,
        f.debt.rate,
        f.debt.payment,
        due_day
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn close(pool: &SqlitePool, id: i64, closed: Month) -> Result<(), sqlx::Error> {
    let closed_at = closed.first_day();
    sqlx::query!(
        "UPDATE accounts SET status = 'closed', closed_at = ? WHERE id = ?",
        closed_at,
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn reopen(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE accounts SET status = 'active', closed_at = NULL WHERE id = ?",
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// 實體刪除；呼叫前須以 `domain::account::check_delete` 確認沒有快照金額。
pub async fn delete(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM accounts WHERE id = ?", id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 此帳戶有金額的快照：(筆數, 最早月份, 最晚月份)。
pub async fn entry_stats(
    pool: &SqlitePool,
    id: i64,
) -> Result<(i64, Option<Month>, Option<Month>), sqlx::Error> {
    let r = sqlx::query!(
        r#"SELECT COUNT(*) AS "count!: i64", MIN(s.date) AS "first?: String", MAX(s.date) AS "last?: String"
           FROM snapshot_entries e JOIN snapshots s ON s.id = e.snapshot_id
           WHERE e.account_id = ?"#,
        id
    )
    .fetch_one(pool)
    .await?;
    let month = |d: Option<String>| d.as_deref().and_then(Month::from_date);
    Ok((r.count, month(r.first), month(r.last)))
}

/// 依新的 id 順序重寫 sort_order（0, 1, 2, …）。
pub async fn set_order(pool: &SqlitePool, ids: &[i64]) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    for (i, id) in ids.iter().enumerate() {
        let order = i as i64;
        sqlx::query!("UPDATE accounts SET sort_order = ? WHERE id = ?", order, id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// 此帳戶是否已有持股紀錄。
pub async fn has_holdings(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM snapshot_holdings WHERE account_id = ?) AS "has!: bool""#,
        id
    )
    .fetch_one(pool)
    .await
}
