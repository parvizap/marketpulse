//! Persisted user settings (theme, refresh rate, watchlist, weights, filters).

use marketpulse_core::{default_instruments, find_instrument, Weights};
use serde::{Deserialize, Serialize};
use marketpulse_core::Timeframe;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_refresh_interval")]
    pub refresh_interval_secs: u64,
    #[serde(default = "default_selected_symbol")]
    pub selected_symbol: String,
    #[serde(default = "default_selected_tf")]
    pub selected_tf: Timeframe,
    #[serde(default = "default_watchlist")]
    pub watchlist: Vec<String>,
    #[serde(default)]
    pub weights: Weights,
    #[serde(default = "default_news_importance")]
    pub news_importance: String,
    #[serde(default)]
    pub news_currency: Option<String>,
    #[serde(default = "default_auto_refresh")]
    pub auto_refresh: bool,
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_refresh_interval() -> u64 {
    20
}

fn default_selected_symbol() -> String {
    "EUR/USD".to_string()
}

fn default_watchlist() -> Vec<String> {
    default_instruments()
        .into_iter()
        .map(|instrument| instrument.symbol)
        .collect()
}

fn default_news_importance() -> String {
    "high".to_string()
}

fn default_selected_tf() -> Timeframe {
    Timeframe::H1
}

fn default_auto_refresh() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            refresh_interval_secs: default_refresh_interval(),
            selected_symbol: default_selected_symbol(),
            selected_tf: Timeframe::H1,
            watchlist: default_watchlist(),
            weights: Weights::default(),
            news_importance: default_news_importance(),
            news_currency: None,
            auto_refresh: default_auto_refresh(),
        }
    }
}

impl Settings {
    /// Coerce values into the supported domain and drop unknown watchlist
    /// entries. Called on load and on every PUT.
    pub fn normalized(mut self) -> Self {
        self.theme = if self.theme.eq_ignore_ascii_case("light") {
            "light".to_string()
        } else {
            "dark".to_string()
        };
        self.refresh_interval_secs = self.refresh_interval_secs.clamp(5, 300);

        let supported: Vec<String> = default_instruments()
            .into_iter()
            .map(|instrument| instrument.symbol)
            .collect();
        self.watchlist.retain(|symbol| {
            supported.iter().any(|supported| supported.eq_ignore_ascii_case(symbol))
        });
        self.watchlist
            .dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        if self.watchlist.is_empty() {
            self.watchlist = supported.clone();
        }
        if !self
            .watchlist
            .iter()
            .any(|symbol| symbol.eq_ignore_ascii_case(&self.selected_symbol))
        {
            self.selected_symbol = self.watchlist[0].clone();
        }
        // Keep the selected instrument resolvable even if a watchlist update
        // removed it while the client still had the old detail open.
        if find_instrument(&self.selected_symbol).is_none() {
            self.selected_symbol = self.watchlist[0].clone();
        }

        self.weights = self.weights.sanitized();
        if self.weights.directional_sum() <= 0.0 {
            self.weights = Weights::default();
        }
        if !["high", "medium", "low", "all"].contains(&self.news_importance.as_str()) {
            self.news_importance = "high".to_string();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let settings = Settings::default();
        assert_eq!(settings.theme, "dark");
        assert_eq!(settings.refresh_interval_secs, 20);
        assert_eq!(settings.watchlist.len(), 7);
        assert!(settings
            .watchlist
            .iter()
            .all(|symbol| find_instrument(symbol).is_some()));
    }

    #[test]
    fn unknown_symbols_are_dropped_and_selection_fixed() {
        let mut settings = Settings::default();
        settings.watchlist = vec!["EUR/USD".into(), "NOPE/USD".into()];
        settings.selected_symbol = "NOPE/USD".into();
        let settings = settings.normalized();
        assert_eq!(settings.watchlist, vec!["EUR/USD".to_string()]);
        assert_eq!(settings.selected_symbol, "EUR/USD");
    }

    #[test]
    fn empty_watchlist_restores_default() {
        let mut settings = Settings::default();
        settings.watchlist = Vec::new();
        assert_eq!(settings.normalized().watchlist.len(), 7);
    }

    #[test]
    fn refresh_interval_is_clamped() {
        let mut settings = Settings::default();
        settings.refresh_interval_secs = 500;
        assert_eq!(settings.normalized().refresh_interval_secs, 300);
    }

    #[test]
    fn invalid_weights_fall_back_to_defaults() {
        let mut settings = Settings::default();
        settings.weights.rsi = -1.0;
        settings.weights.macd = 0.0;
        settings.weights.ema = 0.0;
        settings.weights.momentum = 0.0;
        settings.weights.ma_cross = 0.0;
        settings.weights.adx = 2.0;
        let settings = settings.normalized();
        // Negative RSI is dropped, leaving no directional weight.
        assert_eq!(settings.weights, Weights::default());
    }
}