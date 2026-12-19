//! Economic calendar model and importance classification.
//!
//! The application never synthesizes event values. If a provider cannot supply
//! a release, the event is omitted (or the whole provider reports unavailable);
//! previous/forecast/actual remain optional and are rendered as "n/a".

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::traits::{EconomicCalendarProvider, ProviderError, ProviderStatus};

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Importance {
    High,
    Medium,
    Low,
}

impl Importance {
    pub fn label(self) -> &'static str {
        match self {
            Importance::High => "HIGH",
            Importance::Medium => "MEDIUM",
            Importance::Low => "LOW",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            Importance::High => 3,
            Importance::Medium => 2,
            Importance::Low => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventStatus {
    Upcoming,
    Released,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomicEvent {
    pub title: String,
    pub currency: Option<String>,
    pub country: String,
    pub event_time: DateTime<Utc>,
    pub importance: Importance,
    pub previous: Option<String>,
    pub forecast: Option<String>,
    pub actual: Option<String>,
    /// "up", "down" or "neutral" when the provider supplies a consensus beat/miss.
    pub impact_direction: Option<String>,
    pub status: EventStatus,
    pub source: String,
    pub url: Option<String>,
}

/// Conservative keyword classification. Providers should supply an explicit
/// importance when their source defines one; this is the fallback for raw feeds.
pub fn classify_importance(title: &str, category: Option<&str>) -> Importance {
    let text = format!("{} {}", title, category.unwrap_or("")).to_lowercase();

    const HIGH: &[&str] = &[
        "interest rate",
        "interest rate decision",
        "fomc",
        "federal reserve",
        "cpi",
        "consumer price index",
        "core inflation",
        "payroll",
        "nonfarm payroll",
        "gdp",
        "unemployment",
        "central bank",
        "monetary policy",
        "rate decision",
        "ministers of finance",
        "finance ministry",
    ];
    const MEDIUM: &[&str] = &[
        "retail sales",
        "pmi",
        "purchasing managers",
        "ppi",
        "producer price",
        "trade balance",
        "consumer confidence",
        "business confidence",
        "industrial production",
        "jobless claims",
        "capacity utilization",
    ];

    if HIGH.iter().any(|keyword| text.contains(keyword)) {
        Importance::High
    } else if MEDIUM.iter().any(|keyword| text.contains(keyword)) {
        Importance::Medium
    } else {
        Importance::Low
    }
}

/// Provider used when no calendar source is configured. It always reports an
/// explicit unavailable status and never returns fabricated events.
pub struct UnavailableCalendar {
    reason: String,
}

impl Default for UnavailableCalendar {
    fn default() -> Self {
        Self {
            reason: "No economic-calendar provider is configured. No events are fabricated.".to_string(),
        }
    }
}

impl UnavailableCalendar {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

#[async_trait]
impl EconomicCalendarProvider for UnavailableCalendar {
    fn status(&self) -> ProviderStatus {
        ProviderStatus {
            name: "none".into(),
            available: false,
            message: self.reason.clone(),
            last_success: None,
        }
    }

    async fn events(&self, _limit: usize) -> Result<Vec<EconomicEvent>, ProviderError> {
        Err(ProviderError::Unavailable(self.reason.clone()))
    }
}