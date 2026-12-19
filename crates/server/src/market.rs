//! Market data orchestration: quote refresh, candle cache (memory + SQLite),
//! per-timeframe sentiment computation, and the snapshot API payload.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use marketpulse_core::{
    analyze, find_instrument, Candle, Quote, Sentiment, SentimentError, Timeframe, Weights,
};
use marketpulse_providers::{
    HistoricalDataProvider, MarketDataProvider, ProviderError, ProviderStatus,
};
use serde::Serialize;
use tokio::sync::RwLock;

use crate::db::Db;
use crate::settings::Settings;

const HISTORY_TTL: Duration = Duration::minutes(10);
const SENTIMENT_TTL: Duration = Duration::minutes(1);
const QUERY_MAX_AGE: Duration = Duration::seconds(15);

#[derive(Clone, Debug, Serialize)]
pub struct MarketSnapshot {
    pub generated_at: DateTime<Utc>,
    pub provider: ProviderStatus,
    pub quotes: Vec<Quote>,
    pub sentiments: Vec<Sentiment>,
    pub last_error: Option<String>,
    pub watchlist: Vec<String>,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct HistoryKey {
    symbol: String,
    timeframe: Timeframe,
}

struct CachedHistory {
    candles: Vec<Candle>,
    fetched_at: DateTime<Utc>,
}

struct CachedSentiment {
    sentiment: Sentiment,
    fetched_at: DateTime<Utc>,
}

#[derive(Clone)]
struct QuotesState {
    quotes: Vec<Quote>,
    last_success: Option<DateTime<Utc>>,
    last_error: Option<String>,
    provider: ProviderStatus,
}

pub struct MarketService {
    provider: Arc<dyn MarketDataProvider>,
    historical: Arc<dyn HistoricalDataProvider>,
    db: Arc<Db>,
    history_cache: RwLock<HashMap<HistoryKey, CachedHistory>>,
    sentiment_cache: RwLock<HashMap<HistoryKey, CachedSentiment>>,
    quotes: RwLock<QuotesState>,
}

impl MarketService {
    pub fn new(
        provider: Arc<dyn MarketDataProvider>,
        historical: Arc<dyn HistoricalDataProvider>,
        db: Arc<Db>,
    ) -> Self {
        Self {
            provider,
            historical,
            db,
            history_cache: RwLock::new(HashMap::new()),
            sentiment_cache: RwLock::new(HashMap::new()),
            quotes: RwLock::new(QuotesState {
                quotes: Vec::new(),
                last_success: None,
                last_error: None,
                provider: ProviderStatus {
                    name: "yahoo".into(),
                    available: false,
                    message: "Initializing market data".into(),
                    last_success: None,
                },
            }),
        }
    }

    pub async fn snapshot(&self, settings: &Settings) -> MarketSnapshot {
        let stale = {
            let quotes = self.quotes.read().await;
            quotes.quotes.is_empty()
                || quotes
                    .last_success
                    .map(|time| Utc::now() - time > QUERY_MAX_AGE)
                    .unwrap_or(true)
        };
        if stale {
            let refreshed = self.refresh_quotes(&settings.watchlist).await;
            *self.quotes.write().await = refreshed;
        }

        let quotes_state = (*self.quotes.read().await).clone();
        let mut sentiments = Vec::new();
        for symbol in &settings.watchlist {
            match self.sentiment_for(symbol, Timeframe::H1, &settings.weights).await {
                Ok(sentiment) => sentiments.push(sentiment),
                Err(error) => sentiments.push(Sentiment::unavailable(
                    symbol,
                    Timeframe::H1,
                    format!("Market data unavailable: {error}"),
                )),
            }
        }

        MarketSnapshot {
            generated_at: Utc::now(),
            provider: quotes_state.provider.clone(),
            quotes: quotes_state.quotes,
            sentiments,
            last_error: quotes_state.last_error.clone(),
            watchlist: settings.watchlist.clone(),
        }
    }

    pub async fn detail(
        &self,
        symbol: &str,
        timeframe: Timeframe,
        weights: &Weights,
    ) -> Result<Sentiment, ProviderError> {
        self.sentiment_for(symbol, timeframe, weights).await
    }

    pub async fn refresh(&self, settings: &Settings) -> MarketSnapshot {
        let refreshed = self.refresh_quotes(&settings.watchlist).await;
        *self.quotes.write().await = refreshed;
        self.invalidate_sentiments().await;
        self.snapshot(settings).await
    }

    pub async fn invalidate_sentiments(&self) {
        self.sentiment_cache.write().await.clear();
    }

    async fn sentiment_for(
        &self,
        symbol: &str,
        timeframe: Timeframe,
        weights: &Weights,
    ) -> Result<Sentiment, ProviderError> {
        let key = HistoryKey {
            symbol: symbol.to_string(),
            timeframe,
        };
        if let Some(cached) = self.sentiment_cache.read().await.get(&key) {
            if cached.fetched_at > Utc::now() - SENTIMENT_TTL {
                return Ok(cached.sentiment.clone());
            }
        }

        let candles = self.get_history(symbol, timeframe).await?;
        let sentiment = match analyze(symbol, timeframe, &candles, weights) {
            Ok(sentiment) => sentiment,
            Err(SentimentError::Insufficient {
                candle_count,
                required,
            }) => Sentiment::unavailable(
                symbol,
                timeframe,
                format!("Insufficient historical data: {candle_count} candles, {required} required"),
            ),
            Err(SentimentError::NoComponents) => Sentiment::unavailable(
                symbol,
                timeframe,
                "No usable directional components".to_string(),
            ),
        };

        self.sentiment_cache
            .write()
            .await
            .insert(key, CachedSentiment {
                sentiment: sentiment.clone(),
                fetched_at: Utc::now(),
            });
        Ok(sentiment)
    }

    async fn get_history(&self, symbol: &str, timeframe: Timeframe) -> Result<Vec<Candle>, ProviderError> {
        let key = HistoryKey {
            symbol: symbol.to_string(),
            timeframe,
        };
        if let Some(cached) = self.history_cache.read().await.get(&key) {
            if cached.fetched_at > Utc::now() - HISTORY_TTL {
                return Ok(cached.candles.clone());
            }
        }

        if let Some((fetched_at, candles)) = self.db.load_history(symbol, &timeframe.label()) {
            if fetched_at > Utc::now() - HISTORY_TTL {
                self.history_cache
                    .write()
                    .await
                    .insert(key, CachedHistory {
                        candles: candles.clone(),
                        fetched_at,
                    });
                return Ok(candles);
            }
        }

        let instrument = find_instrument(symbol)
            .ok_or_else(|| ProviderError::Invalid(format!("unknown instrument: {symbol}")))?;
        let candles = self.historical.historical(&instrument, timeframe).await?;
        let fetched_at = Utc::now();
        if let Err(error) = self.db.save_history(symbol, &timeframe.label(), &candles) {
            tracing::warn!("could not persist candles for {symbol} {}: {error}", timeframe.label());
        }
        self.history_cache
            .write()
            .await
            .insert(key, CachedHistory {
                candles: candles.clone(),
                fetched_at,
            });
        Ok(candles)
    }

    async fn refresh_quotes(&self, symbols: &[String]) -> QuotesState {
        let instruments: Vec<marketpulse_core::InstrumentSpec> = symbols
            .iter()
            .filter_map(|symbol| find_instrument(symbol))
            .collect();
        let mut set = tokio::task::JoinSet::new();
        for instrument in instruments {
            let provider = Arc::clone(&self.provider);
            set.spawn(async move { provider.quote(&instrument).await });
        }

        let mut refreshed = Vec::new();
        let mut errors = Vec::new();
        while let Some(result) = set.join_next().await {
            match result {
                Ok(Ok(quote)) => refreshed.push(quote),
                Ok(Err(error)) => errors.push(error.to_string()),
                Err(join_error) => errors.push(format!("quote task failed: {join_error}")),
            }
        }

        let previous = (*self.quotes.read().await).clone();
        let order: HashMap<String, usize> = symbols
            .iter()
            .enumerate()
            .map(|(index, symbol)| (symbol.clone(), index))
            .collect();
        let mut merged = previous.quotes.clone();
        for quote in &refreshed {
            if let Some(existing) = merged
                .iter_mut()
                .find(|existing| existing.symbol == quote.symbol)
            {
                *existing = quote.clone();
            } else {
                merged.push(quote.clone());
            }
        }
        let refreshed_symbols: HashSet<String> = refreshed
            .iter()
            .map(|quote| quote.symbol.clone())
            .collect();
        for quote in &mut merged {
            quote.stale = !refreshed_symbols.contains(&quote.symbol);
        }
        merged.sort_by(|a, b| {
            order.get(&a.symbol)
                .unwrap_or(&usize::MAX)
                .cmp(order.get(&b.symbol).unwrap_or(&usize::MAX))
        });

        let now = Utc::now();
        let last_success = if refreshed.is_empty() {
            previous.last_success
        } else {
            Some(now)
        };
        let message = if refreshed.is_empty() {
            errors
                .last()
                .cloned()
                .unwrap_or_else(|| "No quotes returned by provider".to_string())
        } else {
            format!("{} quote(s) refreshed", refreshed.len())
        };

        QuotesState {
            quotes: merged,
            last_success,
            last_error: errors.last().cloned(),
            provider: ProviderStatus {
                name: "yahoo".into(),
                available: !refreshed.is_empty(),
                message,
                last_success,
            },
        }
    }
}