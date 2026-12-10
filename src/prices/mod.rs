//! 外部價格來源：每天抓一次收盤價存進 `prices`，不在頁面載入時即時抓取。
//!
//! 台股：證交所（上市）與櫃買中心（上櫃）的官方 OpenAPI，不需要 key。
//! 價格日期取回應中的 `Date`（民國年），不用抓取當天的日期：證交所 OpenAPI 會落後一個交易日。
//! BTC：MAX（MaiCoin）`btctwd` 最新成交價，日期為成交時間的台北日期。

mod max;
mod tw;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sqlx::SqlitePool;

use crate::db;
use crate::db::prices::Quote;
use crate::domain::holding::BTC;
use crate::domain::month::TAIPEI_UTC_OFFSET_SECS;
use crate::domain::price::fetch_due;
use crate::domain::time::LocalDateTime;

/// 價格來源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// 證交所（上市）
    Twse,
    /// 櫃買中心（上櫃）
    Tpex,
    /// MAX（BTC/TWD）
    Max,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Twse, Source::Tpex, Source::Max];

    /// 存在 `price_fetches.source` 的代碼。
    pub fn key(self) -> &'static str {
        match self {
            Source::Twse => "twse",
            Source::Tpex => "tpex",
            Source::Max => "max",
        }
    }

    /// 此來源提供哪些標的的價格。
    fn covers(self, symbol: &str) -> bool {
        match self {
            Source::Twse | Source::Tpex => symbol != BTC,
            Source::Max => symbol == BTC,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::Twse => "上市（證交所）",
            Source::Tpex => "上櫃（櫃買中心）",
            Source::Max => "BTC（MAX）",
        }
    }

    fn url(self) -> &'static str {
        match self {
            Source::Twse => "https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL",
            Source::Tpex => "https://www.tpex.org.tw/openapi/v1/tpex_mainboard_daily_close_quotes",
            Source::Max => "https://max-api.maicoin.com/api/v3/ticker?market=btctwd",
        }
    }

    fn parse(self, body: &str) -> Result<Vec<Quote>, String> {
        match self {
            Source::Twse => tw::parse_twse(body),
            Source::Tpex => tw::parse_tpex(body),
            Source::Max => max::parse_ticker(body),
        }
    }
}

/// 回應大小上限（櫃買中心含權證，約 5 MB）。
const BODY_LIMIT: u64 = 32 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(60);

/// HTTPS 用 rustls + ring（不用 aws-lc-rs，建置不需要 C／CMake 工具鏈）。
/// rustls 0.23.48 起 ring provider 標為 deprecated（不支援後量子金鑰交換）；
/// 只用來抓公開的收盤價，沒有機密資料，可以接受。
#[allow(deprecated)]
fn crypto_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(crypto_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(TIMEOUT))
        .user_agent("asset-tracker")
        .build()
        .into()
}

/// 下載（阻塞式，請在 `spawn_blocking` 中呼叫）。
fn download(url: &str) -> Result<String, String> {
    agent()
        .get(url)
        .call()
        .map_err(|e| format!("連線失敗：{e}"))?
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_string()
        .map_err(|e| format!("讀取回應失敗：{e}"))
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_iso() -> String {
    LocalDateTime::from_unix_secs(now_unix(), TAIPEI_UTC_OFFSET_SECS).iso8601()
}

/// 抓一個來源並寫入有帳戶設定的標的；此來源沒有相關標的時不下載。
pub async fn fetch(pool: &SqlitePool, source: Source) -> Result<(), sqlx::Error> {
    let symbols: Vec<String> = db::prices::tracked_symbols(pool)
        .await?
        .into_iter()
        .filter(|s| source.covers(s))
        .collect();
    if symbols.is_empty() {
        return Ok(());
    }
    let result = tokio::task::spawn_blocking(move || download(source.url()))
        .await
        .map_err(|e| format!("下載工作中斷：{e}"))
        .and_then(|r| r)
        .and_then(|body| source.parse(&body));
    let at = now_iso();
    match result {
        Ok(quotes) => {
            let last_date = quotes.iter().map(|q| q.date.clone()).max();
            let tracked: Vec<Quote> = quotes
                .into_iter()
                .filter(|q| symbols.contains(&q.symbol))
                .collect();
            db::prices::upsert(pool, &tracked).await?;
            db::prices::record_success(pool, source.key(), &at, last_date.as_deref()).await?;
            tracing::info!(
                "{}：價格日期 {}，寫入 {} 筆",
                source.label(),
                last_date.as_deref().unwrap_or("—"),
                tracked.len()
            );
        }
        Err(e) => {
            tracing::warn!("{} 收盤價抓取失敗：{e}", source.label());
            db::prices::record_failure(pool, source.key(), &at, &e).await?;
        }
    }
    Ok(())
}

/// 檢查每個來源，該抓的就抓（上次成功早於最近一個 07:00）。
async fn run_due(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    for source in Source::ALL {
        let status = db::prices::status(pool, source.key()).await?;
        if fetch_due(status.last_success_at.as_deref(), now_unix()) {
            fetch(pool, source).await?;
        }
    }
    Ok(())
}

/// 背景排程：啟動時檢查一次，之後每個整點檢查（07:00 抓當天、失敗時每小時重試）。
pub fn spawn(pool: SqlitePool) {
    tokio::spawn(async move {
        loop {
            if let Err(e) = run_due(&pool).await {
                tracing::warn!("收盤價排程：資料庫錯誤：{e}");
            }
            let secs = 3600 - now_unix().rem_euclid(3600) + 5;
            tokio::time::sleep(Duration::from_secs(secs as u64)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_cover_their_symbols() {
        assert!(Source::Twse.covers("0050") && Source::Tpex.covers("00679B"));
        assert!(!Source::Twse.covers("BTC"));
        assert!(Source::Max.covers("BTC") && !Source::Max.covers("0050"));
    }
}
