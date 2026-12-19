//! Provider abstractions and shared error/status types.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use marketpulse_core::{Candle, InstrumentSpec, Quote, Timeframe};

use crate::news::EconomicEvent;

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProviderStatus {
    pub name: String,
    pub available: bool,
    pub message: String,
    pub last_success: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum ProviderError {
    #[error("HTTP {status}: {message}")]
    Http {
        status: u16,
        message: String,
        retry_after: Option<std::time::Duration>,
    },
    #[error("request failed: {0}")]
    Request(String),
    #[error("invalid provider response: {0}")]
    Invalid(String),
    #[error("provider unavailable: {0}")]
    Unavailable(String),
}

impl ProviderError {
    pub fn retryable(&self) -> bool {
        match self {
            ProviderError::Http { status, .. } => *status == 429 || *status >= 500,
            ProviderError::Request(_) | ProviderError::Unavailable(_) => true,
            ProviderError::Invalid(_) => false,
        }
    }

    pub fn retry_after(&self) -> Option<std::time::Duration> {
        match self {
            ProviderError::Http { retry_after, .. } => *retry_after,
            _ => None,
        }
    }
}

/// Live/latest quotes. Implementations must never substitute simulated prices
/// for missing data: they return an error instead.
#[async_trait]
pub trait MarketDataProvider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn quote(&self, instrument: &InstrumentSpec) -> Result<Quote, ProviderError>;
}

/// Historical candles for indicator calculation.
#[async_trait]
pub trait HistoricalDataProvider: Send + Sync {
    async fn historical(
        &self,
        instrument: &InstrumentSpec,
        timeframe: Timeframe,
    ) -> Result<Vec<Candle>, ProviderError>;
}

/// Economic calendar. The default implementation is honest about being
/// unavailable; it does not invent events.
#[async_trait]
pub trait EconomicCalendarProvider: Send + Sync {
    fn status(&self) -> ProviderStatus;
    async fn events(&self, limit: usize) -> Result<Vec<EconomicEvent>, ProviderError>;
}