use std::net::SocketAddr;
use std::path::PathBuf;

const DEFAULT_LISTEN_ADDR: &str = "127.0.0.1:3000";

/// 執行期設定，全部來自環境變數（開發時可寫在 `.env`）。
#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub listen_addr: SocketAddr,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let database_url =
            std::env::var("DATABASE_URL").map_err(|_| "缺少環境變數 DATABASE_URL".to_string())?;
        let listen_addr = std::env::var("LISTEN_ADDR")
            .unwrap_or_else(|_| DEFAULT_LISTEN_ADDR.to_string())
            .parse()
            .map_err(|e| format!("LISTEN_ADDR 格式錯誤：{e}"))?;
        Ok(Self {
            database_url,
            listen_addr,
        })
    }
}

/// 由 `DATABASE_URL` 取出 SQLite 檔案路徑；記憶體資料庫回傳 `None`。
pub fn sqlite_file_path(url: &str) -> Option<PathBuf> {
    let rest = url
        .strip_prefix("sqlite://")
        .or_else(|| url.strip_prefix("sqlite:"))?;
    let path = rest.split('?').next().unwrap_or("");
    (!path.is_empty() && path != ":memory:").then(|| PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_sqlite_file_path() {
        assert_eq!(
            sqlite_file_path("sqlite:dev.db"),
            Some(PathBuf::from("dev.db"))
        );
        assert_eq!(
            sqlite_file_path("sqlite:///srv/asset.db?mode=rwc"),
            Some(PathBuf::from("/srv/asset.db"))
        );
        assert_eq!(sqlite_file_path("sqlite::memory:"), None);
        assert_eq!(sqlite_file_path("postgres://x"), None);
    }
}
