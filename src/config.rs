use std::net::SocketAddr;
use std::path::PathBuf;

const DEFAULT_LISTEN_ADDR: &str = "127.0.0.1:3000";

/// 執行期設定，全部來自環境變數（開發時可寫在 `.env`）。
#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub listen_addr: SocketAddr,
    /// 是否每天抓收盤價；`PRICE_FETCH=off` 關閉（不能連外網的部署）
    pub price_fetch: bool,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let database_url =
            std::env::var("DATABASE_URL").map_err(|_| "缺少環境變數 DATABASE_URL".to_string())?;
        let listen_addr = std::env::var("LISTEN_ADDR")
            .unwrap_or_else(|_| DEFAULT_LISTEN_ADDR.to_string())
            .parse()
            .map_err(|e| format!("LISTEN_ADDR 格式錯誤：{e}"))?;
        let price_fetch = parse_switch(std::env::var("PRICE_FETCH").ok().as_deref())
            .map_err(|v| format!("PRICE_FETCH 只能是 on 或 off，收到「{v}」"))?;
        Ok(Self {
            database_url,
            listen_addr,
            price_fetch,
        })
    }
}

/// 開關型環境變數：未設定為開；`on`／`off`（也接受 true/false、1/0，不分大小寫）。
fn parse_switch(raw: Option<&str>) -> Result<bool, String> {
    match raw.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "on" | "true" | "1") => Ok(true),
        Some("off" | "false" | "0") => Ok(false),
        Some(_) => Err(raw.unwrap_or_default().to_string()),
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
    fn parses_switch() {
        assert_eq!(parse_switch(None), Ok(true));
        assert_eq!(parse_switch(Some("on")), Ok(true));
        assert_eq!(parse_switch(Some(" OFF ")), Ok(false));
        assert_eq!(parse_switch(Some("0")), Ok(false));
        assert!(parse_switch(Some("maybe")).is_err());
    }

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
