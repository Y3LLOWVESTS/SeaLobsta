// crates/hr-features/src/feature_set.rs
use hr_core::{Candle, Timeframe};
use serde::{Deserialize, Serialize};

use crate::indicators::{
    atr_series, bollinger_bandwidth_last, bollinger_last, ema_last, ema_slope_norm, rsi_last,
    simple_return, zscore_last,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureSet {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub epoch_secs: u64,

    // price context
    pub close: f64,

    // EMA features
    pub ema_fast: f64,       // e.g. 12
    pub ema_slow: f64,       // e.g. 26
    pub ema_slope_norm: f64, // normalized slope of fast EMA

    // Volatility features
    pub atr: f64,     // ATR in price units
    pub atr_pct: f64, // ATR / close

    // Returns
    pub ret_1: f64, // 1-candle return
    pub ret_n: f64, // N-candle return (dynamic)

    // --- NEW: extra context for patterns (serde(default) keeps old journals readable) ---
    #[serde(default)]
    pub bb_mid: f64,
    #[serde(default)]
    pub bb_upper: f64,
    #[serde(default)]
    pub bb_lower: f64,
    /// (upper-lower)/mid
    #[serde(default)]
    pub bb_bw: f64,
    /// Close position in the band: 0=lower, 1=upper
    #[serde(default)]
    pub bb_pos: f64,
    /// Z-score of recent bandwidth (low => “squeeze-ish”)
    #[serde(default)]
    pub bb_bw_z: f64,

    #[serde(default)]
    pub rsi_14: f64,
}

impl FeatureSet {
    pub fn compute(symbol: &str, tf: Timeframe, candles: &[Candle]) -> Option<Self> {
        // NEW: lower warmup requirement so UI becomes "real" fast
        if candles.len() < 12 {
            return None;
        }

        let last = candles.last()?;
        let close = last.close.abs().max(1e-9);

        let prices: Vec<f64> = candles.iter().map(|c| c.close).collect();

        // EMA periods: if we don't have enough history for slow EMA, just approximate using what's available
        // (ema_last warm-starts from first price so it still returns a usable value)
        let ema_fast = ema_last(&prices, 12)?;
        let ema_slow = ema_last(&prices, 26).unwrap_or(ema_fast);

        // slope: if insufficient history for lookback=8, degrade gracefully
        let ema_slope_norm = ema_slope_norm(&prices, 12, 8).unwrap_or_else(|| {
            // fallback: shorter lookback if available
            let lb = (prices.len().saturating_sub(2)).min(4);
            if lb >= 2 {
                ema_slope_norm(&prices, 12, lb).unwrap_or(0.0)
            } else {
                0.0
            }
        });

        // ATR: needs at least 2 candles; series function handles short lengths
        let atr_s = atr_series(candles, 14);
        let atr = *atr_s.last().unwrap_or(&0.0);
        let atr_pct = if close.abs() < 1e-9 { 0.0 } else { atr / close };

        let ret_1 = simple_return(&prices, 1).unwrap_or(0.0);

        // dynamic N return: prefer 10, but use max available
        let n = if prices.len() > 10 { 10 } else { prices.len() - 1 };
        let ret_n = simple_return(&prices, n).unwrap_or(0.0);

        // --- Bollinger ---
        let (bb_mid, bb_upper, bb_lower) = bollinger_last(&prices, 20, 2.0).unwrap_or((0.0, 0.0, 0.0));
        let bb_bw = bollinger_bandwidth_last(&prices, 20, 2.0).unwrap_or(0.0);
        let bb_pos = {
            let denom = (bb_upper - bb_lower).abs();
            if denom < 1e-12 {
                0.5
            } else {
                ((close - bb_lower) / denom).clamp(0.0, 1.0)
            }
        };

        // Bandwidth z-score: compute last ~60 bandwidth points if possible
        let bb_bw_z = {
            let window = 20usize;
            if prices.len() >= window + 10 {
                let mut bws: Vec<f64> = Vec::new();
                for i in window..=prices.len() {
                    let slice = &prices[i - window..i];
                    if let Some((mid, up, lo)) = bollinger_last(slice, window, 2.0) {
                        let m = mid.abs().max(1e-12);
                        bws.push(((up - lo).abs() / m).max(0.0));
                    }
                }
                zscore_last(&bws, 30).unwrap_or(0.0)
            } else {
                0.0
            }
        };

        // --- RSI ---
        let rsi_14 = rsi_last(&prices, 14).unwrap_or(0.0);

        Some(Self {
            symbol: symbol.to_string(),
            timeframe: tf,
            epoch_secs: last.ts_epoch_secs,
            close,
            ema_fast,
            ema_slow,
            ema_slope_norm,
            atr,
            atr_pct,
            ret_1,
            ret_n,
            bb_mid,
            bb_upper,
            bb_lower,
            bb_bw,
            bb_pos,
            bb_bw_z,
            rsi_14,
        })
    }
}