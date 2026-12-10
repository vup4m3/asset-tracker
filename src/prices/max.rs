//! MAX（MaiCoin）公開行情：`/api/v3/ticker?market=btctwd`。

use serde::Deserialize;

use crate::db::prices::Quote;
use crate::domain::holding::BTC;
use crate::domain::month::TAIPEI_UTC_OFFSET_SECS;
use crate::domain::price::parse_price_rounded;
use crate::domain::time::LocalDateTime;

#[derive(Deserialize)]
struct Ticker {
    market: String,
    /// 成交時間（Unix 秒）
    at: i64,
    /// 最新成交價（字串，例：`1595045.3`）
    last: String,
}

/// 價格四捨五入到整數元（每 BTC），日期為成交時間的台北日期。
pub fn parse_ticker(body: &str) -> Result<Vec<Quote>, String> {
    let t: Ticker = serde_json::from_str(body).map_err(|e| format!("MAX 回應格式不符：{e}"))?;
    if t.market != "btctwd" {
        return Err(format!("MAX 回應的市場不符：{}", t.market));
    }
    let price =
        parse_price_rounded(&t.last).ok_or_else(|| format!("MAX 價格不合法：{}", t.last))?;
    let d = LocalDateTime::from_unix_secs(t.at, TAIPEI_UTC_OFFSET_SECS);
    Ok(vec![Quote {
        symbol: BTC.to_string(),
        date: format!("{:04}-{:02}-{:02}", d.year, d.month, d.day),
        price,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ticker() {
        // 1796903972 = 2026-12-10T11:59:32Z = 台北 19:59
        let body = r#"{"market":"btctwd","at":1796903972,"buy":"1594000.0","sell":"1595100.0","last":"1595045.3","vol":"12.3"}"#;
        assert_eq!(
            parse_ticker(body).unwrap(),
            [Quote {
                symbol: "BTC".into(),
                date: "2026-12-10".into(),
                price: 1_595_045
            }]
        );
        assert!(parse_ticker(r#"{"market":"ethtwd","at":1,"last":"1.0"}"#).is_err());
        assert!(parse_ticker(r#"{"market":"btctwd","at":1,"last":""}"#).is_err());
        assert!(parse_ticker("{}").is_err());
    }
}
