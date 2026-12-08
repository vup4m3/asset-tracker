//! 嵌入執行檔的靜態檔（`static/`）。

use axum::extract::Path;
use axum::http::header;
use axum::response::IntoResponse;
use rust_embed::Embed;

use crate::error::AppError;

#[derive(Embed)]
#[folder = "static/"]
struct Assets;

pub async fn serve(Path(path): Path<String>) -> Result<impl IntoResponse, AppError> {
    let file = Assets::get(&path).ok_or(AppError::NotFound)?;
    Ok(([(header::CONTENT_TYPE, content_type(&path))], file.data))
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}
