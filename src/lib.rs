//! asset-tracker：個人資產與債務的每月記錄。

pub mod config;
pub mod db;
pub mod domain;
pub mod error;
pub mod routes;

use sqlx::SqlitePool;

/// 所有 handler 共用的狀態。
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
}

/// 組出完整的 router。
pub fn app(pool: SqlitePool) -> axum::Router {
    routes::router().with_state(AppState { pool })
}
