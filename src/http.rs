//! 對外 HTTP：收盤價下載與推播通知共用的 ureq agent，以及台北時間的「現在」。

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::domain::month::TAIPEI_UTC_OFFSET_SECS;
use crate::domain::time::LocalDateTime;

const TIMEOUT: Duration = Duration::from_secs(60);

/// HTTPS 用 rustls + ring（不用 aws-lc-rs，建置不需要 C／CMake 工具鏈）。
/// rustls 0.23.48 起 ring provider 標為 deprecated（不支援後量子金鑰交換）；
/// 只用來抓公開的收盤價與送出提醒文字，可以接受。
#[allow(deprecated)]
fn crypto_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

pub fn agent() -> ureq::Agent {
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

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 台北時間的現在。
pub fn now_local() -> LocalDateTime {
    LocalDateTime::from_unix_secs(now_unix(), TAIPEI_UTC_OFFSET_SECS)
}

pub fn now_iso() -> String {
    now_local().iso8601()
}

/// 背景排程：下一個整點過 5 秒。
pub fn until_next_hour() -> Duration {
    Duration::from_secs((3600 - now_unix().rem_euclid(3600) + 5) as u64)
}
