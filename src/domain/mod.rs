//! 純邏輯：只接收與回傳普通 struct，不得依賴 sqlx 或 axum。

pub mod account;
pub mod allocation;
pub mod backup;
pub mod change;
pub mod debt;
pub mod export;
pub mod form;
pub mod history;
pub mod holding;
pub mod money;
pub mod month;
pub mod notify;
pub mod price;
pub mod snapshot;
pub mod summary;
pub mod time;
pub mod trend;
