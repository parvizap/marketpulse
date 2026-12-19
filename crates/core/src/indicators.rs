//! Technical indicators: EMA, RSI (Wilder), MACD, ADX (Wilder) and momentum.
//!
//! All functions are pure and return `None` when there is not enough data for
//! the configured period. The sentiment engine treats missing components as
//! unavailable and renormalises the remaining weights.

use crate::model::Candle;

/// Exponential moving average. The first value is the SMA seed; subsequent
/// values use the standard recursive formula. Returns `None` if `period` is
/// zero or there are fewer bars than `period`.
pub fn ema(closes: &[f64], period: usize) -> Option<Vec<f64>> {
    if period == 0 || closes.len() < period {
        return None;
    }
    let mut out = vec![0.0; closes.len()];
    let seed: f64 = closes[..period].iter().sum::<f64>() / period as f64;
    out[..period].fill(seed);
    let mut previous = seed;
    let k = 2.0 / (period as f64 + 1.0);
    for index in period..closes.len() {
        previous = previous + k * (closes[index] - previous);
        out[index] = previous;
    }
    Some(out)
}

/// Relative Strength Index using Wilder smoothing.
pub fn rsi(closes: &[f64], period: usize) -> Option<f64> {
    if period == 0 || closes.len() <= period {
        return None;
    }
    let mut gain_sum = 0.0;
    let mut loss_sum = 0.0;
    for i in 1..=period {
        let change = closes[i] - closes[i - 1];
        if change >= 0.0 {
            gain_sum += change;
        } else {
            loss_sum -= change;
        }
    }
    let mut avg_gain = gain_sum / period as f64;
    let mut avg_loss = loss_sum / period as f64;

    for i in (period + 1)..closes.len() {
        let change = closes[i] - closes[i - 1];
        let gain = if change > 0.0 { change } else { 0.0 };
        let loss = if change < 0.0 { -change } else { 0.0 };
        avg_gain = (avg_gain * (period - 1) as f64 + gain) / period as f64;
        avg_loss = (avg_loss * (period - 1) as f64 + loss) / period as f64;
    }

    if avg_loss == 0.0 {
        return Some(if avg_gain == 0.0 { 50.0 } else { 100.0 });
    }
    let rs = avg_gain / avg_loss;
    Some(100.0 - 100.0 / (1.0 + rs))
}



pub struct Macd {
    pub line: Vec<f64>,
    pub signal: Vec<f64>,
    pub histogram: Vec<f64>,
}

/// MACD (12, 26, 9 by default). The line is EMA(fast) - EMA(slow); the signal
/// is an EMA of the line; the histogram is line - signal.
pub fn macd(closes: &[f64], fast: usize, slow: usize, signal: usize) -> Option<Macd> {
    if fast == 0 || slow == 0 || signal == 0 || fast >= slow || closes.len() < slow + signal {
        return None;
    }
    let fast_ema = ema(closes, fast)?;
    let slow_ema = ema(closes, slow)?;
    let line: Vec<f64> = fast_ema
        .iter()
        .zip(slow_ema.iter())
        .map(|(f, s)| f - s)
        .collect();
    let signal_ema = ema(&line, signal)?;
    let histogram: Vec<f64> = line
        .iter()
        .zip(signal_ema.iter())
        .map(|(l, s)| l - s)
        .collect();
    Some(Macd {
        line,
        signal: signal_ema,
        histogram,
    })
}

/// Wilder-smoothed average true range / directional-index ADX.
pub fn adx(candles: &[Candle], period: usize) -> Option<f64> {
    if period == 0 || candles.len() < 2 * period + 1 {
        return None;
    }
    let mut plus_dm = Vec::with_capacity(candles.len() - 1);
    let mut minus_dm = Vec::with_capacity(candles.len() - 1);
    let mut tr = Vec::with_capacity(candles.len() - 1);

    for pair in candles.windows(2) {
        let prev = &pair[0];
        let cur = &pair[1];
        let up = cur.high - prev.high;
        let down = prev.low - cur.low;
        plus_dm.push(if up > down && up > 0.0 { up } else { 0.0 });
        minus_dm.push(if down > up && down > 0.0 { down } else { 0.0 });
        let true_range = (cur.high - cur.low)
            .max((cur.high - prev.close).abs())
            .max((cur.low - prev.close).abs());
        tr.push(true_range);
    }

    let atr = wilder_smooth(&tr, period)?;
    let plus_sm = wilder_smooth(&plus_dm, period)?;
    let minus_sm = wilder_smooth(&minus_dm, period)?;

    let mut dx_values = Vec::with_capacity(tr.len());
    for i in 0..tr.len() {
        if atr[i] <= 0.0 {
            dx_values.push(0.0);
            continue;
        }
        let plus_di = 100.0 * plus_sm[i] / atr[i];
        let minus_di = 100.0 * minus_sm[i] / atr[i];
        let sum = plus_di + minus_di;
        if sum <= 0.0 {
            dx_values.push(0.0);
        } else {
            dx_values.push(100.0 * (plus_di - minus_di).abs() / sum);
        }
    }

    let smoothed_dx = wilder_smooth(&dx_values, period)?;
    smoothed_dx.last().copied()
}

fn wilder_smooth(values: &[f64], period: usize) -> Option<Vec<f64>> {
    if period == 0 || values.len() < period {
        return None;
    }
    let mut out = vec![0.0; values.len()];
    let mut previous: f64 = values[..period].iter().sum::<f64>() / period as f64;
    out[period - 1] = previous;
    for index in period..values.len() {
        previous = (previous * (period - 1) as f64 + values[index]) / period as f64;
        out[index] = previous;
    }
    Some(out)
}

/// Rate of change over `period` bars, in percent.
pub fn roc(closes: &[f64], period: usize) -> Option<f64> {
    if period == 0 || closes.len() <= period {
        return None;
    }
    let base = closes[closes.len() - 1 - period];
    if base == 0.0 {
        return None;
    }
    Some((closes[closes.len() - 1] / base - 1.0) * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ema_seeds_with_sma() {
        let values = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let ema = ema(&values, 3).expect("EMA should be available");
        assert_eq!(ema.len(), values.len());
        assert_eq!(&ema[2..], &[2.0, 3.0, 4.0]);
    }

    #[test]
    fn ema_requires_enough_bars() {
        assert_eq!(ema(&[1.0, 2.0], 5), None);
        assert_eq!(ema(&[], 0), None);
    }

    #[test]
    fn rsi_is_extreme_in_monotonic_series() {
        let up: Vec<f64> = (1..=30).map(|v| v as f64).collect();
        let down: Vec<f64> = (1..=30).rev().map(|v| v as f64).collect();
        let flat = vec![5.0; 30];
        assert!((rsi(&up, 14).unwrap() - 100.0).abs() < 1e-9);
        assert!((rsi(&down, 14).unwrap() - 0.0).abs() < 1e-9);
        assert!((rsi(&flat, 14).unwrap() - 50.0).abs() < 1e-9);
    }

    #[test]
    fn rsi_requires_period_plus_one_bar() {
        assert_eq!(rsi(&[1.0, 2.0, 3.0], 14), None);
    }

    #[test]
    fn macd_histogram_equals_line_minus_signal() {
        let closes: Vec<f64> = (1..=80).map(|i| 100.0 + (i as f64 * 0.7).sin() * 5.0 + i as f64 * 0.2).collect();
        let macd = macd(&closes, 12, 26, 9).expect("MACD should be available");
        assert_eq!(macd.line.len(), closes.len());
        assert_eq!(macd.signal.len(), closes.len());
        assert_eq!(macd.histogram.len(), closes.len());
        for ((line, signal), hist) in macd
            .line
            .iter()
            .zip(&macd.signal)
            .zip(&macd.histogram)
            .take(20)
        {
            assert!((line - signal - hist).abs() < 1e-9);
        }
    }

    #[test]
    fn adx_is_high_for_a_strong_trend() {
        let mut candles = Vec::new();
        let mut price = 100.0;
        for i in 0..120 {
            price += 1.0 + (i % 3) as f64 * 0.1;
            candles.push(Candle {
                ts: chrono::DateTime::from_timestamp(i as i64 * 3600, 0).unwrap(),
                open: price - 0.5,
                high: price + 1.0,
                low: price - 1.5,
                close: price,
                volume: Some(10),
            });
        }
        let value = adx(&candles, 14).expect("ADX should be available");
        assert!(value > 40.0, "expected strong ADX, got {value}");
    }

    #[test]
    fn adx_requires_enough_bars() {
        let candles: Vec<Candle> = (0..20)
            .map(|i| Candle {
                ts: chrono::DateTime::from_timestamp(i as i64 * 3600, 0).unwrap(),
                open: 100.0,
                high: 101.0,
                low: 99.0,
                close: 100.0,
                volume: None,
            })
            .collect();
        assert_eq!(adx(&candles, 14), None);
    }

    #[test]
    fn roc_is_percent_change() {
        assert!((roc(&[10.0, 11.0], 1).unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(roc(&[10.0, 11.0], 2), None);
    }
}