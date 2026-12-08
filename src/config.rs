use std::net::SocketAddr;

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
