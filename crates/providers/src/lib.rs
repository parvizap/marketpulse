//! Provider traits and the concrete Yahoo Finance implementation.
//!
//! Adding a provider means implementing these traits (and constructing it in
//! `server::state`); indicators, caching and the UI do not change.

pub mod news;
pub mod traits;
pub mod yahoo;

pub use news::{classify_importance, EconomicEvent, EventStatus, Importance, UnavailableCalendar};
pub use traits::{
    EconomicCalendarProvider, HistoricalDataProvider, MarketDataProvider, ProviderError,
    ProviderStatus,
};
pub use yahoo::YahooProvider;