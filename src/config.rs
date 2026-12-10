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
    /// 推播提醒的網址（ntfy 相容，例：`https://ntfy.sh/my-topic`）；未設定則不推播
    pub notify_url: Option<String>,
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
        let notify_url = parse_notify_url(std::env::var("NOTIFY_URL").ok().as_deref())?;
        Ok(Self {
            database_url,
            listen_addr,
            price_fetch,
            notify_url,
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

/// `NOTIFY_URL`：空白視為未設定；必須是 http(s) 網址。
fn parse_notify_url(raw: Option<&str>) -> Result<Option<String>, String> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some(url) if notify_host(url).is_some() => Ok(Some(url.to_string())),
        Some(url) => Err(format!(
            "NOTIFY_URL 必須是 http:// 或 https:// 網址，收到「{url}」"
        )),
    }
}

/// 網址的主機部分（給 `/data` 顯示；主題名稱可能是祕密，不顯示完整網址）。
pub fn notify_host(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    (!host.is_empty()).then(|| host.to_string())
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
    fn parses_notify_url() {
        assert_eq!(parse_notify_url(None), Ok(None));
        assert_eq!(parse_notify_url(Some(" ")), Ok(None));
        assert_eq!(
            parse_notify_url(Some("https://ntfy.sh/abc")),
            Ok(Some("https://ntfy.sh/abc".into()))
        );
        assert!(parse_notify_url(Some("ntfy.sh/abc")).is_err());
        assert!(parse_notify_url(Some("https://")).is_err());
        assert_eq!(
            notify_host("https://ntfy.sh/secret").as_deref(),
            Some("ntfy.sh")
        );
        assert_eq!(
            notify_host("http://user:pw@10.0.0.2:8080/t").as_deref(),
            Some("10.0.0.2:8080")
        );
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
