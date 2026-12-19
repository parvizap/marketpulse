//! Yahoo Finance chart endpoint implementation.
//!
//! This is an unofficial, keyless REST endpoint used for a local desktop tool.
//! It publishes last/price and OHLC history but not a bid/ask book. All network
//! failures are surfaced as provider errors; the server never substitutes
//! synthetic prices.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use marketpulse_core::{
    aggregate_candles, Candle, InstrumentSpec, Quote, Timeframe, Trend,
};
use reqwest::Url;
use serde::Deserialize;

use crate::traits::{HistoricalDataProvider, MarketDataProvider, ProviderError};

const DEFAULT_BASE_URL: &str = "https://query1.finance.yahoo.com";

#[derive(Debug, Clone)]
pub struct YahooProvider {
    client: reqwest::Client,
    base_url: String,
}

impl Default for YahooProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl YahooProvider {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .user_agent("MarketPulse/0.1 (local Rust dashboard)")
            .build()
            .expect("build reqwest client");
        Self {
            client,
            base_url: DEFAULT_BASE_URL.into(),
        }
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        let mut provider = Self::new();
        provider.base_url = base_url.into();
        provider
    }

    fn chart_url(&self, symbol: &str, range: &str, interval: &str) -> Url {
        let mut url = Url::parse(&self.base_url).expect("valid Yahoo base URL");
        {
            let mut segments = url.path_segments_mut().expect("relative URL");
            segments.push("v8").push("finance").push("chart").push(symbol);
        }
        url.query_pairs_mut()
            .append_pair("range", range)
            .append_pair("interval", interval);
        url
    }

    async fn get_chart(
        &self,
        symbol: &str,
        range: &str,
        interval: &str,
    ) -> Result<ChartResponse, ProviderError> {
        let url = self.chart_url(symbol, range, interval);
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| ProviderError::Request(error.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok())
                .map(std::time::Duration::from_secs);
            let body = response.text().await.unwrap_or_default();
            return Err(ProviderError::Http {
                status: status.as_u16(),
                message: body.chars().take(500).collect(),
                retry_after,
            });
        }
        response
            .json::<ChartResponse>()
            .await
            .map_err(|error| ProviderError::Invalid(format!("JSON decode: {error}")))
    }
}

#[derive(Debug, Deserialize)]
struct ChartResponse {
    chart: Chart,
}

#[derive(Debug, Deserialize)]
struct Chart {
    #[serde(default)]
    result: Option<Vec<ChartResult>>,
    #[serde(default)]
    error: Option<YahooError>,
}

#[derive(Debug, Deserialize)]
struct YahooError {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChartResult {
    meta: Meta,
    #[serde(default)]
    timestamp: Vec<i64>,
    #[serde(default)]
    indicators: Indicators,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
struct Meta {
    #[serde(rename = "regularMarketPrice", default)]
    regular_market_price: Option<f64>,
    #[serde(rename = "previousClose", default)]
    previous_close: Option<f64>,
    #[serde(rename = "regularMarketTime", default)]
    regular_market_time: Option<i64>,
    #[serde(rename = "currency", default)]
    currency: Option<String>,
    #[serde(rename = "exchangeName", default)]
    exchange_name: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct Indicators {
    #[serde(default)]
    quote: Vec<QuoteData>,
}

#[derive(Debug, Deserialize, Default)]
struct QuoteData {
    #[serde(default)]
    open: Vec<Option<f64>>,
    #[serde(default)]
    high: Vec<Option<f64>>,
    #[serde(default)]
    low: Vec<Option<f64>>,
    #[serde(default)]
    close: Vec<Option<f64>>,
}

fn extract(
    response: ChartResponse,
) -> Result<(Meta, Vec<i64>, QuoteData), ProviderError> {
    if let Some(error) = response.chart.error {
        let message = error
            .description
            .or(error.code)
            .unwrap_or_else(|| "unknown Yahoo error".to_string());
        return Err(ProviderError::Invalid(message));
    }
    let result = response
        .chart
        .result
        .and_then(|mut results| if results.is_empty() { None } else { Some(results.remove(0)) })
        .ok_or_else(|| ProviderError::Invalid("empty chart result".to_string()))?;
    let quote = result
        .indicators
        .quote
        .into_iter()
        .next()
        .ok_or_else(|| ProviderError::Invalid("missing quote data".to_string()))?;
    Ok((result.meta, result.timestamp, quote))
}

fn finite_price(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

#[async_trait]
impl MarketDataProvider for YahooProvider {
    fn name(&self) -> &'static str {
        "yahoo"
    }

    async fn quote(&self, instrument: &InstrumentSpec) -> Result<Quote, ProviderError> {
        let response = self
            .get_chart(&instrument.yahoo_symbol, "1d", "1h")
            .await?;
        let (meta, timestamps, quote_data) = extract(response)?;
        let price = meta
            .regular_market_price
            .or_else(|| quote_data.close.last().and_then(|value| *value))
            .filter(|value| finite_price(*value))
            .ok_or_else(|| ProviderError::Invalid("missing positive price".to_string()))?;

        let previous_close = meta
            .previous_close
            .filter(|value| finite_price(*value))
            .or_else(|| {
                quote_data
                    .close
                    .iter()
                    .rev()
                    .nth(1)
                    .and_then(|value| *value)
                    .filter(|value| finite_price(*value))
            })
            .unwrap_or(price);

        let change = price - previous_close;
        let change_pct = if previous_close > 0.0 {
            change / previous_close * 100.0
        } else {
            0.0
        };
        let trend = if change_pct > 0.01 {
            Trend::Bullish
        } else if change_pct < -0.01 {
            Trend::Bearish
        } else {
            Trend::Neutral
        };

        let updated_at = meta
            .regular_market_time
            .and_then(|seconds| DateTime::from_timestamp(seconds, 0))
            .unwrap_or_else(Utc::now);

        let mut note = String::from(
            "Yahoo Finance REST snapshot; bid/ask is not published by this endpoint. May be delayed.",
        );
        if instrument.is_gold() {
            note.push_str(" Gold proxy: COMEX GC=F futures; spot XAU/USD is unavailable on this free endpoint.");
        }
        if timestamps.is_empty() {
            note.push(' ');
            note.push_str("No intraday timestamps returned; price comes from quote meta.");
        }

        Ok(Quote {
            symbol: instrument.symbol.clone(),
            name: instrument.name.clone(),
            asset_class: instrument.asset_class,
            bid: None,
            ask: None,
            spread: None,
            price,
            previous_close,
            change,
            change_pct,
            trend,
            updated_at,
            source: self.name().to_string(),
            delayed: true,
            stale: false,
            note: Some(note),
        })
    }
}

#[async_trait]
impl HistoricalDataProvider for YahooProvider {
    async fn historical(
        &self,
        instrument: &InstrumentSpec,
        timeframe: Timeframe,
    ) -> Result<Vec<Candle>, ProviderError> {
        let spec = timeframe.spec();
        let response = self
            .get_chart(&instrument.yahoo_symbol, spec.range, spec.interval)
            .await?;
        let (_meta, timestamps, quote) = extract(response)?;

        let mut candles = Vec::with_capacity(timestamps.len());
        for (index, timestamp) in timestamps.iter().enumerate() {
            let open = match quote.open.get(index).and_then(|value| *value) {
                Some(value) if finite_price(value) => value,
                _ => continue,
            };
            let high = match quote.high.get(index).and_then(|value| *value) {
                Some(value) if finite_price(value) => value,
                _ => continue,
            };
            let low = match quote.low.get(index).and_then(|value| *value) {
                Some(value) if finite_price(value) => value,
                _ => continue,
            };
            let close = match quote.close.get(index).and_then(|value| *value) {
                Some(value) if finite_price(value) => value,
                _ => continue,
            };
            let Some(timestamp) = DateTime::from_timestamp(*timestamp, 0) else {
                continue;
            };
            candles.push(Candle {
                ts: timestamp,
                open,
                high,
                low,
                close,
                volume: None,
            });
        }

        if candles.len() < 10 {
            return Err(ProviderError::Invalid(format!(
                "only {} usable candles returned for {}",
                candles.len(),
                timeframe.label()
            )));
        }

        let candles = if let Some(minutes) = spec.aggregate_minutes {
            aggregate_candles(&candles, minutes)
        } else {
            candles
        };
        if candles.len() < 10 {
            return Err(ProviderError::Invalid(format!(
                "only {} aggregated candles for {}",
                candles.len(),
                timeframe.label()
            )));
        }

        Ok(candles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chart_sample() {
        let json = r#"{
          "chart": {
            "result": [{
              "meta": {
                "regularMarketPrice": 1.1,
                "previousClose": 1.08,
                "regularMarketTime": 1700003600,
                "currency": "USD",
                "exchangeName": "CCY"
              },
              "timestamp": [1700000000, 1700003600],
              "indicators": {
                "quote": [{
                  "open": [1.09, 1.1],
                  "high": [1.1, 1.12],
                  "low": [1.08, 1.09],
                  "close": [1.1, 1.11]
                }]
              }
            }],
            "error": null
          }
        }"#;
        let response: ChartResponse = serde_json::from_str(json).expect("valid sample");
        let (meta, timestamps, quote) = extract(response).expect("extract should succeed");
        assert_eq!(timestamps.len(), 2);
        assert_eq!(quote.close.last().and_then(|value| *value), Some(1.11));
        assert_eq!(meta.regular_market_price, Some(1.1));
        assert_eq!(meta.previous_close, Some(1.08));
    }

    #[test]
    fn reports_yahoo_errors() {
        let json = r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found"}}}"#;
        let response: ChartResponse = serde_json::from_str(json).expect("valid sample");
        let error = extract(response).expect_err("should fail");
        assert!(matches!(error, ProviderError::Invalid(_)));
    }
}