use askama::Template;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};

/// 統一的錯誤型別；所有 handler 都回傳 `Result<_, AppError>`。
#[derive(Debug)]
pub enum AppError {
    /// 資料庫錯誤：回 500，細節只寫進 log。
    Db(sqlx::Error),
    /// 模板渲染錯誤：回 500，細節只寫進 log。
    Render(askama::Error),
    /// 檔案讀寫錯誤（例：匯入前備份）：回 500，細節只寫進 log。
    Io(std::io::Error),
    /// 找不到資源：回 404。
    NotFound,
    /// 使用者輸入不合法：回 422，訊息直接顯示給使用者。
    Validation(String),
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<askama::Error> for AppError {
    fn from(e: askama::Error) -> Self {
        Self::Render(e)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Db(e) => write!(f, "資料庫錯誤：{e}"),
            Self::Render(e) => write!(f, "模板渲染錯誤：{e}"),
            Self::Io(e) => write!(f, "檔案讀寫錯誤：{e}"),
            Self::NotFound => write!(f, "找不到資源"),
            Self::Validation(msg) => write!(f, "輸入錯誤：{msg}"),
        }
    }
}

impl std::error::Error for AppError {}

#[derive(Template)]
#[template(path = "error.html")]
struct ErrorPage<'a> {
    title: &'a str,
    message: &'a str,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, title, message) = match &self {
            Self::Db(_) | Self::Render(_) | Self::Io(_) => {
                tracing::error!("{self}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "系統錯誤",
                    "伺服器發生錯誤，詳情請查看紀錄。",
                )
            }
            Self::NotFound => (StatusCode::NOT_FOUND, "找不到頁面", "您要找的資料不存在。"),
            Self::Validation(msg) => (StatusCode::UNPROCESSABLE_ENTITY, "輸入錯誤", msg.as_str()),
        };
        let body = ErrorPage { title, message }
            .render()
            .unwrap_or_else(|_| format!("{title}：{message}"));
        (status, Html(body)).into_response()
    }
}
