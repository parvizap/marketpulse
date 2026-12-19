//! Sentiment engine: combines independent technical readings into one
//! -100…+100 "Technical Sentiment" score.
//!
//! ADX is deliberately *not* a directional vote. It measures trend strength and
//! scales the confidence/magnitude of the score, so a strong ADX can amplify a
//! valid directional signal but cannot flip its sign.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::indicators::{adx, ema, macd, rsi, roc};
use crate::model::{Candle, Timeframe};

pub const MIN_CANDLES: usize = 50;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Weights {
    pub rsi: f64,
    pub macd: f64,
    pub ema: f64,
    pub momentum: f64,
    pub ma_cross: f64,
    /// ADX modulation strength: 0 = ignored, 1 = full 0.5–1.0 confidence band.
    pub adx: f64,
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            rsi: 0.25,
            macd: 0.20,
            ema: 0.20,
            momentum: 0.15,
            ma_cross: 0.10,
            adx: 1.0,
        }
    }
}

impl Weights {
    pub fn directional_sum(&self) -> f64 {
        self.rsi + self.macd + self.ema + self.momentum + self.ma_cross
    }

    /// Reject non-finite/negative weights and keep ADX in [0, 1].
    pub fn sanitized(&self) -> Self {
        let clean = |value: f64| {
            if value.is_finite() && value > 0.0 {
                value
            } else {
                0.0
            }
        };
        Self {
            rsi: clean(self.rsi),
            macd: clean(self.macd),
            ema: clean(self.ema),
            momentum: clean(self.momentum),
            ma_cross: clean(self.ma_cross),
            adx: self.adx.clamp(0.0, 1.0).finite_or(1.0),
        }
    }
}

trait FiniteOr {
    fn finite_or(self, fallback: f64) -> f64;
}

impl FiniteOr for f64 {
    fn finite_or(self, fallback: f64) -> f64 {
        if self.is_finite() {
            self
        } else {
            fallback
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SentimentState {
    StrongBullish,
    Bullish,
    Neutral,
    Bearish,
    StrongBearish,
}

impl SentimentState {
    pub fn label(&self) -> &'static str {
        match self {
            SentimentState::StrongBullish => "Strong Bullish",
            SentimentState::Bullish => "Bullish",
            SentimentState::Neutral => "Neutral",
            SentimentState::Bearish => "Bearish",
            SentimentState::StrongBearish => "Strong Bearish",
        }
    }

    fn from_score(score: f64) -> Self {
        if score >= 60.0 {
            SentimentState::StrongBullish
        } else if score >= 20.0 {
            SentimentState::Bullish
        } else if score > -20.0 {
            SentimentState::Neutral
        } else if score > -60.0 {
            SentimentState::Bearish
        } else {
            SentimentState::StrongBearish
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Component {
    pub id: String,
    pub label: String,
    pub score: f64,
    pub weight: f64,
    /// Weighted contribution to the normalised directional base score.
    pub contribution: f64,
    pub available: bool,
    pub kind: ComponentKind,
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    Vote,
    Modulator,
}

#[derive(Clone, Debug, Serialize)]
pub struct IndicatorValues {
    pub rsi: Option<f64>,
    pub macd_line: Option<f64>,
    pub macd_signal: Option<f64>,
    pub macd_histogram: Option<f64>,
    pub ema20: Option<f64>,
    pub ema50: Option<f64>,
    pub ema200: Option<f64>,
    pub adx: Option<f64>,
    pub momentum_pct: Option<f64>,
    pub ema20_ema50_gap_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Sentiment {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub score: f64,
    pub bullish_pct: f64,
    pub bearish_pct: f64,
    pub state: SentimentState,
    pub components: Vec<Component>,
    pub indicators: IndicatorValues,
    pub adx_trend_strength: f64,
    pub candle_count: usize,
    pub sufficient: bool,
    pub error: Option<String>,
    pub as_of: DateTime<Utc>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum SentimentError {
    #[error("insufficient historical data: {candle_count} candles, {MIN_CANDLES} required")]
    Insufficient {
        candle_count: usize,
        required: usize,
    },
    #[error("no usable directional components")]
    NoComponents,
}

/// ADX modulation factor in [0.5, 1.0] when `strength` is 1; 1.0 when ADX is
/// missing or the modulation weight is zero. ADX never determines direction.
pub fn adx_modulation(adx: Option<f64>, strength: f64) -> f64 {
    let strength = strength.clamp(0.0, 1.0);
    let normalized = adx
        .map(|value| (value / 50.0).clamp(0.0, 1.0))
        .unwrap_or(1.0);
    1.0 - 0.5 * strength + 0.5 * strength * normalized
}

fn rsi_score(value: f64) -> f64 {
    (value - 50.0).mul_add(2.0, 0.0).clamp(-100.0, 100.0)
}

fn macd_score(macd: &crate::indicators::Macd, close: f64) -> f64 {
    let line = macd.line.last().copied().unwrap_or(0.0);
    let histogram = macd.histogram.last().copied().unwrap_or(0.0);
    if close <= 0.0 {
        return 0.0;
    }
    // The line carries direction; the histogram confirms momentum. Using only
    // the histogram would penalise a steady trend whose line is converging.
    let line_pct = line / close * 100.0;
    let histogram_pct = histogram / close * 100.0;
    let line_score = 100.0 * (line_pct / 0.10).tanh();
    let histogram_score = 100.0 * (histogram_pct / 0.25).tanh();
    (0.65 * line_score + 0.35 * histogram_score).clamp(-100.0, 100.0)
}

fn ema_score(close: f64, ema20: Option<f64>, ema50: Option<f64>, ema200: Option<f64>) -> Option<(f64, Option<String>)> {
    let anchor = ema200.or(ema50).or(ema20)?;
    if anchor <= 0.0 {
        return None;
    }
    let price_part = 100.0 * ((close / anchor - 1.0) * 20.0).tanh();
    // Score agreement with price versus each available EMA. Do not use the
    // fast/slow ordering alone: on a steady linear trend all EMAs lag by one
    // step and their ordering is not informative.
    let mut votes = 0.0;
    for ema in [ema20, ema50, ema200].into_iter().flatten() {
        if close > ema {
            votes += 1.0;
        } else if close < ema {
            votes -= 1.0;
        }
    }
    let alignment = votes / 3.0;
    let score = 0.70 * price_part + 0.30 * 100.0 * alignment;
    let note = if ema200.is_some() {
        None
    } else {
        Some("EMA200 unavailable; EMA50 used as the long-term anchor".into())
    };
    Some((score.clamp(-100.0, 100.0), note))
}

fn ma_cross_score(ema20: Option<f64>, ema50: Option<f64>) -> Option<f64> {
    let fast = ema20?;
    let slow = ema50?;
    if slow <= 0.0 {
        return None;
    }
    Some((100.0 * (((fast / slow - 1.0) * 10.0).tanh())).clamp(-100.0, 100.0))
}

/// Calculate sentiment from candles ordered oldest → newest.
pub fn analyze(
    symbol: &str,
    timeframe: Timeframe,
    candles: &[Candle],
    weights: &Weights,
) -> Result<Sentiment, SentimentError> {
    let weights = weights.sanitized();
    if candles.len() < MIN_CANDLES {
        return Err(SentimentError::Insufficient {
            candle_count: candles.len(),
            required: MIN_CANDLES,
        });
    }

    let closes: Vec<f64> = candles.iter().map(|c| c.close).collect();
    let close = *closes.last().unwrap_or(&0.0);
    let rsi_value = rsi(&closes, 14);
    let macd_values = macd(&closes, 12, 26, 9);
    let ema20_values = ema(&closes, 20);
    let ema50_values = ema(&closes, 50);
    let ema200_values = ema(&closes, 200);
    let adx_value = adx(candles, 14);
    let momentum_value = roc(&closes, 10);

    let ema20 = ema20_values.as_ref().and_then(|v| v.last().copied());
    let ema50 = ema50_values.as_ref().and_then(|v| v.last().copied());
    let ema200 = ema200_values.as_ref().and_then(|v| v.last().copied());
    let macd_line = macd_values.as_ref().and_then(|m| m.line.last().copied());
    let macd_signal = macd_values.as_ref().and_then(|m| m.signal.last().copied());
    let macd_histogram = macd_values.as_ref().and_then(|m| m.histogram.last().copied());

    let mut components: Vec<Component> = Vec::new();

    if let Some(value) = rsi_value {
        let score = rsi_score(value);
        let weight = weights.rsi;
        if weight > 0.0 {
            components.push(Component {
                id: "rsi".into(),
                label: "RSI (14)".into(),
                score,
                weight,
                contribution: 0.0,
                available: true,
                kind: ComponentKind::Vote,
                note: None,
            });
        }
    }

    if let Some(macd) = &macd_values {
        let score = macd_score(macd, close);
        let weight = weights.macd;
        if weight > 0.0 {
            components.push(Component {
                id: "macd".into(),
                label: "MACD (12, 26, 9)".into(),
                score,
                weight,
                contribution: 0.0,
                available: true,
                kind: ComponentKind::Vote,
                note: None,
            });
        }
    }

    if let Some((score, note)) = ema_score(close, ema20, ema50, ema200) {
        let weight = weights.ema;
        if weight > 0.0 {
            components.push(Component {
                id: "ema".into(),
                label: "EMA 20 / 50 / 200 trend".into(),
                score,
                weight,
                contribution: 0.0,
                available: true,
                kind: ComponentKind::Vote,
                note,
            });
        }
    }

    if let Some(value) = momentum_value {
        let score = 100.0 * (value / 5.0).tanh();
        let weight = weights.momentum;
        if weight > 0.0 {
            components.push(Component {
                id: "momentum".into(),
                label: "Price momentum (10-bar ROC)".into(),
                score,
                weight,
                contribution: 0.0,
                available: true,
                kind: ComponentKind::Vote,
                note: None,
            });
        }
    }

    if let Some(score) = ma_cross_score(ema20, ema50) {
        let weight = weights.ma_cross;
        if weight > 0.0 {
            components.push(Component {
                id: "ma_cross".into(),
                label: "EMA 20/50 crossover".into(),
                score,
                weight,
                contribution: 0.0,
                available: true,
                kind: ComponentKind::Vote,
                note: None,
            });
        }
    }

    let directional_sum: f64 = components.iter().map(|c| c.weight).sum();
    if directional_sum <= 0.0 || components.len() < 2 {
        return Err(SentimentError::NoComponents);
    }

    let base: f64 = components
        .iter()
        .map(|c| c.score * c.weight / directional_sum)
        .sum();

    // ADX is added as an explicit, labelled modulator with zero contribution.
    let adx_normalized = adx_value.map(|value| (value / 50.0).clamp(0.0, 1.0));
    components.push(Component {
        id: "adx".into(),
        label: "ADX (14) trend strength".into(),
        score: adx_normalized.unwrap_or(1.0) * 100.0,
        weight: weights.adx,
        contribution: 0.0,
        available: adx_value.is_some(),
        kind: ComponentKind::Modulator,
        note: Some("Trend-strength modulator; it does not determine direction".into()),
    });

    let modulation = adx_modulation(adx_value, weights.adx);
    let score = (base * modulation).clamp(-100.0, 100.0);
    let bullish_pct = (score + 100.0) / 2.0;
    let bearish_pct = (100.0 - score) / 2.0;
    let state = SentimentState::from_score(score);

    for component in components.iter_mut() {
        component.contribution = if component.kind == ComponentKind::Vote {
            component.score * component.weight / directional_sum
        } else {
            0.0
        };
    }

    let mut warnings = Vec::new();
    if ema200.is_none() {
        warnings.push("EMA200 needs 200 bars; the EMA component fell back to EMA50.".into());
    }
    if macd_values.is_none() {
        warnings.push("MACD is unavailable with this candle count.".into());
    }
    if adx_value.is_none() {
        warnings.push("ADX is unavailable with this candle count.".into());
    }
    if candles.len() < 200 {
        warnings.push("Fewer than 200 bars; long-term EMA200 is not available.".into());
    }

    Ok(Sentiment {
        symbol: symbol.to_string(),
        timeframe,
        score,
        bullish_pct,
        bearish_pct,
        state,
        components,
        indicators: IndicatorValues {
            rsi: rsi_value,
            macd_line,
            macd_signal,
            macd_histogram,
            ema20,
            ema50,
            ema200,
            adx: adx_value,
            momentum_pct: momentum_value,
            ema20_ema50_gap_pct: match (ema20, ema50) {
                (Some(fast), Some(slow)) if slow != 0.0 => Some((fast / slow - 1.0) * 100.0),
                _ => None,
            },
        },
        adx_trend_strength: modulation,
        candle_count: candles.len(),
        sufficient: true,
        error: None,
        as_of: candles.last().map(|c| c.ts).unwrap_or_else(Utc::now),
        warnings,
    })
}

impl Sentiment {
    /// A clearly labelled unavailable result, used when history is missing or a
    /// provider fails. It is never a neutral trading opinion.
    pub fn unavailable(symbol: &str, timeframe: Timeframe, message: String) -> Self {
        Self {
            symbol: symbol.to_string(),
            timeframe,
            score: 0.0,
            bullish_pct: 50.0,
            bearish_pct: 50.0,
            state: SentimentState::Neutral,
            components: Vec::new(),
            indicators: IndicatorValues {
                rsi: None,
                macd_line: None,
                macd_signal: None,
                macd_histogram: None,
                ema20: None,
                ema50: None,
                ema200: None,
                adx: None,
                momentum_pct: None,
                ema20_ema50_gap_pct: None,
            },
            adx_trend_strength: 1.0,
            candle_count: 0,
            sufficient: false,
            error: Some(message.clone()),
            as_of: Utc::now(),
            warnings: vec![message],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Candle;

    fn candle(ts: i64, close: f64, high: f64, low: f64) -> Candle {
        Candle {
            ts: chrono::DateTime::from_timestamp(ts, 0).unwrap(),
            open: close,
            high: high.max(close),
            low: low.min(close),
            close,
            volume: Some(10),
        }
    }

    fn trend_candles(count: usize, step: f64) -> Vec<Candle> {
        let mut price = 1.0;
        let mut out = Vec::with_capacity(count);
        let growth = if step >= 0.0 { 1.01 } else { 0.99 };
        for i in 0..count {
            // Clear exponential drift with a small cyclical component: RSI and
            // MACD are non-trivial, but every component points the same way.
            let wave = 0.001 * ((i % 7) as f64 / 3.0 - 1.0);
            price *= growth + wave;
            let ts = i as i64 * 3600;
            out.push(candle(ts, price, price * 1.001, price * 0.999));
        }
        out
    }

    fn flat_candles(count: usize) -> Vec<Candle> {
        (0..count)
            .map(|i| candle(i as i64 * 3600, 1.0, 1.0, 1.0))
            .collect()
    }

    #[test]
    fn default_weights_are_positive_and_directional_sum_is_positive() {
        let weights = Weights::default();
        assert!(weights.directional_sum() > 0.0);
        assert!((weights.adx - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn uptrend_is_bullish() {
        let candles = trend_candles(300, 0.001);
        let sentiment = analyze("EUR/USD", Timeframe::H1, &candles, &Weights::default()).unwrap();
        println!("SCORE={} strength={}", sentiment.score, sentiment.adx_trend_strength);
        for component in &sentiment.components {
            println!(
                "{:<12} score={:.2} weight={:.2} contrib={:.2}",
                component.id, component.score, component.weight, component.contribution
            );
        }
        println!("INDICATORS={:?}", sentiment.indicators);
        assert!(sentiment.score > 50.0, "score was {}", sentiment.score);
        assert!(sentiment.bullish_pct > 75.0);
        assert!(matches!(
            sentiment.state,
            SentimentState::Bullish | SentimentState::StrongBullish
        ));
        assert!(sentiment.sufficient);
    }

    #[test]
    fn downtrend_is_bearish() {
        let candles = trend_candles(400, -0.001);
        let sentiment = analyze("EUR/USD", Timeframe::H1, &candles, &Weights::default()).unwrap();
        assert!(sentiment.score < -50.0, "score was {}", sentiment.score);
        assert!(sentiment.bearish_pct > 75.0);
        assert!(matches!(
            sentiment.state,
            SentimentState::Bearish | SentimentState::StrongBearish
        ));
    }

    #[test]
    fn flat_market_is_neutral() {
        let candles = flat_candles(300);
        let sentiment = analyze("EUR/USD", Timeframe::H1, &candles, &Weights::default()).unwrap();
        assert!(sentiment.score.abs() < 1.0, "score was {}", sentiment.score);
        assert_eq!(sentiment.state, SentimentState::Neutral);
        assert!((sentiment.bullish_pct - 50.0).abs() < 1.0);
        assert!((sentiment.bearish_pct - 50.0).abs() < 1.0);
    }

    #[test]
    fn insufficient_data_is_explicit() {
        let error = analyze("EUR/USD", Timeframe::M5, &flat_candles(40), &Weights::default())
            .unwrap_err();
        match error {
            SentimentError::Insufficient {
                candle_count,
                required,
            } => {
                assert_eq!(candle_count, 40);
                assert_eq!(required, MIN_CANDLES);
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn short_history_warns_about_ema200_but_still_analyzes() {
        let candles = trend_candles(100, 0.001);
        let sentiment = analyze("EUR/USD", Timeframe::H1, &candles, &Weights::default()).unwrap();
        assert!(sentiment.warnings.iter().any(|w| w.contains("EMA200")));
        assert!(sentiment.indicators.ema200.is_none());
        assert!(sentiment.indicators.ema50.is_some());
    }

    #[test]
    fn adx_modulation_is_bounded_and_neutral_without_adx() {
        assert!((adx_modulation(Some(0.0), 1.0) - 0.5).abs() < 1e-12);
        assert!((adx_modulation(Some(50.0), 1.0) - 1.0).abs() < 1e-12);
        assert!((adx_modulation(Some(100.0), 1.0) - 1.0).abs() < 1e-12);
        assert_eq!(adx_modulation(Some(0.0), 0.0), 1.0);
        assert_eq!(adx_modulation(None, 1.0), 1.0);
        assert!(adx_modulation(Some(10.0), 2.0) >= 0.5 && adx_modulation(Some(10.0), 2.0) <= 1.0);
    }

    #[test]
    fn zero_weight_components_are_ignored() {
        let mut weights = Weights::default();
        weights.rsi = 0.0;
        weights.macd = 0.0;
        weights.ema = 0.0;
        weights.momentum = 0.0;
        weights.ma_cross = 0.0;
        weights.adx = 0.0;
        let error = analyze("EUR/USD", Timeframe::H1, &trend_candles(100, 0.001), &weights)
            .unwrap_err();
        assert!(matches!(error, SentimentError::NoComponents));
    }

    #[test]
    fn score_is_clamped_to_negative_hundred() {
        let mut candles = trend_candles(300, -0.01);
        // Make the decline violent so the weighted base is at the floor.
        for candle in &mut candles {
            candle.high = candle.close * 1.5;
            candle.low = candle.close * 0.5;
        }
        let sentiment = analyze("EUR/USD", Timeframe::H1, &candles, &Weights::default()).unwrap();
        assert!(sentiment.score >= -100.0);
        assert!(sentiment.score <= 100.0);
    }
}