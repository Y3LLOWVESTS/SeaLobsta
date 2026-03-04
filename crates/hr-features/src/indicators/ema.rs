// crates/hr-features/src/indicators/ema.rs

/// Compute an EMA series for a slice of prices.
/// Returns a Vec of same length as input, where early values are "warm started"
/// with the first price.
pub fn ema_series(prices: &[f64], period: usize) -> Vec<f64> {
    if prices.is_empty() {
        return vec![];
    }
    let p = period.max(1) as f64;
    let alpha = 2.0 / (p + 1.0);

    let mut out = Vec::with_capacity(prices.len());
    let mut ema = prices[0];
    out.push(ema);

    for &x in prices.iter().skip(1) {
        ema = alpha * x + (1.0 - alpha) * ema;
        out.push(ema);
    }
    out
}

/// Convenience: last EMA value
pub fn ema_last(prices: &[f64], period: usize) -> Option<f64> {
    ema_series(prices, period).last().copied()
}

/// Slope estimate of an EMA series (normalized by last price).
/// Uses (ema[last] - ema[last - lookback]) / lookback / price.
pub fn ema_slope_norm(prices: &[f64], period: usize, lookback: usize) -> Option<f64> {
    if prices.len() < (lookback + 2) {
        return None;
    }
    let ema = ema_series(prices, period);
    let n = ema.len();
    if n <= lookback {
        return None;
    }
    let e0 = ema[n - 1];
    let e1 = ema[n - 1 - lookback];
    let px = prices[n - 1].abs().max(1e-9);
    Some(((e0 - e1) / (lookback as f64)) / px)
}