//! MarketPulse core domain: models, indicators, sentiment and sessions.
//!
//! This crate intentionally has no network, filesystem, or UI dependencies so
//! indicator and timezone logic can be tested and reused independently.

pub mod indicators;
pub mod model;
pub mod sentiment;
pub mod session;

pub use indicators::{adx, ema, macd, rsi, roc};
pub use model::{
    aggregate_candles, find_instrument, default_instruments, AssetClass, Candle, InstrumentSpec,
    Quote, Timeframe, TimeframeSpec, Trend,
};
pub use sentiment::{
    adx_modulation, analyze, Component, ComponentKind, IndicatorValues, Sentiment, SentimentError,
    SentimentState, Weights, MIN_CANDLES,
};
pub use session::{
    london_ny_overlap, new_york_def, sessions_response, session_snapshot, session_window, MarketSession,
    SessionDef, SessionOverlap, SessionResponse,
};