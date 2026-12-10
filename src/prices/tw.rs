//! 證交所、櫃買中心 OpenAPI 的回應解析。

use serde::Deserialize;

use crate::db::prices::Quote;
use crate::domain::price::{parse_price_cents, parse_roc_date};

#[derive(Deserialize)]
struct TwseRow {
    #[serde(rename = "Date")]
    date: String,
    #[serde(rename = "Code")]
    code: String,
    #[serde(rename = "ClosingPrice")]
    close: String,
}

#[derive(Deserialize)]
struct TpexRow {
    #[serde(rename = "Date")]
    date: String,
    #[serde(rename = "SecuritiesCompanyCode")]
    code: String,
    #[serde(rename = "Close")]
    close: String,
}

fn quote(date: &str, code: &str, close: &str) -> Option<Quote> {
    Some(Quote {
        symbol: code.trim().to_ascii_uppercase(),
        date: parse_roc_date(date)?,
        price: parse_price_cents(close)?,
    })
}

/// 證交所 `STOCK_DAY_ALL`；無成交（收盤價空白）的略過。
pub fn parse_twse(body: &str) -> Result<Vec<Quote>, String> {
    let rows: Vec<TwseRow> =
        serde_json::from_str(body).map_err(|e| format!("證交所回應格式不符：{e}"))?;
    Ok(rows
        .iter()
        .filter_map(|r| quote(&r.date, &r.code, &r.close))
        .collect())
}

/// 櫃買中心 `tpex_mainboard_daily_close_quotes`；無成交（` ---`）的略過。
pub fn parse_tpex(body: &str) -> Result<Vec<Quote>, String> {
    let rows: Vec<TpexRow> =
        serde_json::from_str(body).map_err(|e| format!("櫃買中心回應格式不符：{e}"))?;
    Ok(rows
        .iter()
        .filter_map(|r| quote(&r.date, &r.code, &r.close))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_twse() {
        let body = r#"[
          {"Date":"1151209","Code":"2330","Name":"台積電","TradeVolume":"30235682","TradeValue":"63993469736","OpeningPrice":"2110.00","HighestPrice":"2135.00","LowestPrice":"2100.00","ClosingPrice":"2120.00","Change":"-10.0000","Transaction":"117979"},
          {"Date":"1151209","Code":"0050","Name":"元大台灣50","ClosingPrice":"96.90"},
          {"Date":"1151209","Code":"00625K","Name":"無成交","ClosingPrice":""}
        ]"#;
        let q = parse_twse(body).unwrap();
        assert_eq!(
            q,
            [
                Quote {
                    symbol: "2330".into(),
                    date: "2026-12-09".into(),
                    price: 212_000
                },
                Quote {
                    symbol: "0050".into(),
                    date: "2026-12-09".into(),
                    price: 9_690
                },
            ]
        );
        assert!(parse_twse("<html>").is_err());
    }

    #[test]
    fn parses_tpex() {
        let body = r#"[
          {"Date":"1151210","SecuritiesCompanyCode":"00679B","CompanyName":"元大美債20年","Close":"26.54","Change":"+0.19 "},
          {"Date":"1151210","SecuritiesCompanyCode":"7xxxxx","CompanyName":"權證","Close":" ---","Change":" "}
        ]"#;
        let q = parse_tpex(body).unwrap();
        assert_eq!(
            q,
            [Quote {
                symbol: "00679B".into(),
                date: "2026-12-10".into(),
                price: 2_654
            }]
        );
    }
}
