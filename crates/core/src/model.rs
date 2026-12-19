//! Domain models for MarketPulse.
//!
//! These types are provider-agnostic: a provider fills them in, the indicator
//! engine consumes them, and the API/frontend serialises them.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Instrument classes shown by the dashboard.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    Forex,
    Gold,
}

/// A supported instrument. The display symbol is user-facing; `yahoo_symbol`
/// is the provider-specific ticker (kept separate so providers remain swappable).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstrumentSpec {
    pub symbol: String,
    pub yahoo_symbol: String,
    pub name: String,
    pub asset_class: AssetClass,
    pub base: String,
    pub quote: String,
    pub decimals: u8,
}

impl InstrumentSpec {
    pub fn is_gold(&self) -> bool {
        matches!(self.asset_class, AssetClass::Gold)
    }
}

/// The default watchlist, in display order.
pub fn default_instruments() -> Vec<InstrumentSpec> {
    vec![
        InstrumentSpec {
            symbol: "XAU/USD".into(),
            yahoo_symbol: "GC=F".into(),
            name: "Gold (COMEX GC=F proxy)".into(),
            asset_class: AssetClass::Gold,
            base: "XAU".into(),
            quote: "USD".into(),
            decimals: 2,
        },
        InstrumentSpec {
            symbol: "EUR/USD".into(),
            yahoo_symbol: "EURUSD=X".into(),
            name: "Euro / US Dollar".into(),
            asset_class: AssetClass::Forex,
            base: "EUR".into(),
            quote: "USD".into(),
            decimals: 5,
        },
        InstrumentSpec {
            symbol: "GBP/USD".into(),
            yahoo_symbol: "GBPUSD=X".into(),
            name: "British Pound / US Dollar".into(),
            asset_class: AssetClass::Forex,
            base: "GBP".into(),
            quote: "USD".into(),
            decimals: 5,
        },
        InstrumentSpec {
            symbol: "USD/JPY".into(),
            yahoo_symbol: "USDJPY=X".into(),
            name: "US Dollar / Japanese Yen".into(),
            asset_class: AssetClass::Forex,
            base: "USD".into(),
            quote: "JPY".into(),
            decimals: 3,
        },
        InstrumentSpec {
            symbol: "USD/CHF".into(),
            yahoo_symbol: "USDCHF=X".into(),
            name: "US Dollar / Swiss Franc".into(),
            asset_class: AssetClass::Forex,
            base: "USD".into(),
            quote: "CHF".into(),
            decimals: 5,
        },
        InstrumentSpec {
            symbol: "USD/CAD".into(),
            yahoo_symbol: "USDCAD=X".into(),
            name: "US Dollar / Canadian Dollar".into(),
            asset_class: AssetClass::Forex,
            base: "USD".into(),
            quote: "CAD".into(),
            decimals: 5,
        },
        InstrumentSpec {
            symbol: "AUD/USD".into(),
            yahoo_symbol: "AUDUSD=X".into(),
            name: "Australian Dollar / US Dollar".into(),
            asset_class: AssetClass::Forex,
            base: "AUD".into(),
            quote: "USD".into(),
            decimals: 5,
        },
    ]
}

pub fn find_instrument(symbol: &str) -> Option<InstrumentSpec> {
    default_instruments()
        .into_iter()
        .find(|i| i.symbol.eq_ignore_ascii_case(symbol))
}

/// Bullish / bearish / neutral classification for a quote.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Trend {
    Bullish,
    Bearish,
    Neutral,
}

impl Trend {
    pub fn label(&self) -> &'static str {
        match self {
            Trend::Bullish => "Bullish",
            Trend::Bearish => "Bearish",
            Trend::Neutral => "Neutral",
        }
    }
}

/// A live quote. `bid`/`ask`/`spread` are optional because not every provider
/// publishes a two-sided book; the dashboard must render that honestly rather
/// than inventing a spread.
#[derive(Clone, Debug, Serialize)]
pub struct Quote {
    pub symbol: String,
    pub name: String,
    pub asset_class: AssetClass,
    pub bid: Option<f64>,
    pub ask: Option<f64>,
    pub spread: Option<f64>,
    pub price: f64,
    pub previous_close: f64,
    pub change: f64,
    pub change_pct: f64,
    pub trend: Trend,
    pub updated_at: DateTime<Utc>,
    pub source: String,
    /// True when the provider is a REST snapshot rather than a streaming feed.
    pub delayed: bool,
    /// True when the quote is older than the configured freshness limit.
    pub stale: bool,
    pub note: Option<String>,
}

impl Quote {
    pub fn mid(&self) -> Option<f64> {
        match (self.bid, self.ask) {
            (Some(b), Some(a)) if a > 0.0 && b > 0.0 => Some((b + a) / 2.0),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Candle {
    pub ts: DateTime<Utc>,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: Option<u64>,
}

/// Six analysis horizons. H4 is derived from hourly candles; D1 uses daily bars.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Timeframe {
    M5,
    M15,
    M30,
    H1,
    H4,
    D1,
}

impl Timeframe {
    pub const ALL: [Timeframe; 6] = [
        Timeframe::M5,
        Timeframe::M15,
        Timeframe::M30,
        Timeframe::H1,
        Timeframe::H4,
        Timeframe::D1,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Timeframe::M5 => "M5",
            Timeframe::M15 => "M15",
            Timeframe::M30 => "M30",
            Timeframe::H1 => "H1",
            Timeframe::H4 => "H4",
            Timeframe::D1 => "D1",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value.to_ascii_uppercase().as_str() {
            "M5" => Some(Self::M5),
            "M15" => Some(Self::M15),
            "M30" => Some(Self::M30),
            "H1" => Some(Self::H1),
            "H4" => Some(Self::H4),
            "D1" => Some(Self::D1),
            _ => None,
        }
    }
}

/// Provider request shape for a timeframe. `aggregate_minutes` tells the
/// provider/cache layer to combine lower-timeframe candles into this bar.
#[derive(Clone, Debug, Serialize)]
pub struct TimeframeSpec {
    pub timeframe: Timeframe,
    pub interval: &'static str,
    pub range: &'static str,
    pub aggregate_minutes: Option<u32>,
}

impl Timeframe {
    pub fn spec(self) -> TimeframeSpec {
        let (interval, range, aggregate) = match self {
            // 10d is enough for a stable M5 read while keeping the payload small.
            Timeframe::M5 => ("5m", "10d", None),
            Timeframe::M15 => ("15m", "30d", None),
            Timeframe::M30 => ("30m", "30d", None),
            Timeframe::H1 => ("60m", "30d", None),
            Timeframe::H4 => ("60m", "30d", Some(240)),
            Timeframe::D1 => ("1d", "2y", None),
        };
        TimeframeSpec {
            timeframe: self,
            interval,
            range,
            aggregate_minutes: aggregate,
        }
    }
}

/// Aggregate lower-timeframe candles into larger bars. Buckets are aligned to
/// whole UTC minute boundaries, which is appropriate for 24-hour FX/gold quoting.
pub fn aggregate_candles(candles: &[Candle], minutes: u32) -> Vec<Candle> {
    if minutes == 0 || candles.is_empty() {
        return candles.to_vec();
    }
    let bucket_secs = i64::from(minutes) * 60;
    let mut ordered = candles.to_vec();
    ordered.sort_by_key(|c| c.ts.timestamp());

    let mut out: Vec<Candle> = Vec::new();
    let mut iter = ordered.iter().peekable();
    while let Some(first) = iter.next() {
        let bucket = first.ts.timestamp() / bucket_secs * bucket_secs;
        let mut high = first.high;
        let mut low = first.low;
        let mut close = first.close;
        let mut volume = first.volume;

        while let Some(next) = iter.peek() {
            if next.ts.timestamp() / bucket_secs * bucket_secs != bucket {
                break;
            }
            let candle = *next;
            high = high.max(candle.high);
            low = low.min(candle.low);
            close = candle.close;
            volume = match (volume, candle.volume) {
                (Some(a), Some(b)) => Some(a.saturating_add(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            iter.next();
        }

        out.push(Candle {
            ts: chrono::DateTime::from_timestamp(bucket, 0)
                .unwrap_or_else(|| first.ts),
            open: first.open,
            high,
            low,
            close,
            volume,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeframe_specs_are_valid() {
        for tf in Timeframe::ALL {
            let spec = tf.spec();
            assert!(!spec.interval.is_empty());
            assert!(!spec.range.is_empty());
        }
        assert_eq!(Timeframe::H4.spec().aggregate_minutes, Some(240));
        assert_eq!(Timeframe::D1.spec().interval, "1d");
    }

    #[test]
    fn aggregate_ohlc() {
        let base = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let mk = |offset_secs: i64, o: f64, h: f64, l: f64, c: f64| Candle {
            ts: base + chrono::Duration::seconds(offset_secs),
            open: o,
            high: h,
            low: l,
            close: c,
            volume: Some(1),
        };
        let candles = vec![
            mk(0, 10.0, 11.0, 9.0, 10.5),
            mk(60, 10.5, 12.0, 10.0, 11.5),
            mk(120, 11.5, 11.8, 10.8, 11.0),
        ];
        let agg = aggregate_candles(&candles, 120);
        assert_eq!(agg.len(), 1);
        assert_eq!(agg[0].open, 10.0);
        assert_eq!(agg[0].high, 12.0);
        assert_eq!(agg[0].low, 9.0);
        assert_eq!(agg[0].close, 11.0);
        assert_eq!(agg[0].volume, Some(3));
    }

    #[test]
    fn aggregate_preserves_multiple_buckets() {
        let base = chrono::DateTime::from_timestamp(1_700_000_100, 0).unwrap();
        let mut candles = Vec::new();
        for minute in 0..10 {
            candles.push(Candle {
                ts: base + chrono::Duration::minutes(minute),
                open: 1.0,
                high: 1.1,
                low: 0.9,
                close: 1.0 + minute as f64 * 0.01,
                volume: Some(1),
            });
        }
        let agg = aggregate_candles(&candles, 5);
        assert_eq!(agg.len(), 2);
        assert_eq!(agg[0].close, 1.04);
        assert_eq!(agg[1].close, 1.09);
    }

    #[test]
    fn finds_instruments_case_insensitively() {
        assert!(find_instrument("eur/usd").is_some());
        assert!(find_instrument("XAU/USD").is_some());
        assert!(find_instrument("NOPE/USD").is_none());
    }
}