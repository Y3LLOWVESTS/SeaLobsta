// crates/hr-features/src/indicators/atr.rs
use hr_core::Candle;

/// True Range for candle i using previous close.
fn true_range(prev_close: f64, c: &Candle) -> f64 {
    let hl = c.high - c.low;
    let hc = (c.high - prev_close).abs();
    let lc = (c.low - prev_close).abs();
    hl.max(hc).max(lc).max(0.0)
}

/// ATR (Wilder-style smoothing) series. Warm starts with simple average of first `period` TRs.
pub fn atr_series(candles: &[Candle], period: usize) -> Vec<f64> {
    if candles.len() < 2 {
        return vec![];
    }
    let p = period.max(1);
    let mut trs: Vec<f64> = Vec::with_capacity(candles.len() - 1);

    for i in 1..candles.len() {
        let prev_close = candles[i - 1].close;
        let tr = true_range(prev_close, &candles[i]);
        trs.push(tr);
    }

    // Output aligned to candles (we'll return same length as candles, with 0 for first)
    let mut out = vec![0.0; candles.len()];
    if trs.is_empty() {
        return out;
    }

    // Warm start: average first p TRs (or all if shorter)
    let warm_n = p.min(trs.len());
    let mut atr = trs[..warm_n].iter().sum::<f64>() / (warm_n as f64);

    // Place first ATR at index warm_n (since trs starts at candle 1)
    let first_atr_idx = warm_n; // candle index
    if first_atr_idx < out.len() {
        out[first_atr_idx] = atr;
    }

    // Wilder smoothing: atr = (prev_atr*(p-1) + tr) / p
    for i in (warm_n)..trs.len() {
        atr = ((atr * ((p - 1) as f64)) + trs[i]) / (p as f64);
        let candle_idx = i + 1;
        if candle_idx < out.len() {
            out[candle_idx] = atr;
        }
    }

    // Forward-fill early values for convenience
    let mut last = 0.0;
    for v in out.iter_mut() {
        if *v > 0.0 {
            last = *v;
        } else if last > 0.0 {
            *v = last;
        }
    }

    out
}

/// Convenience: last ATR value
pub fn atr_last(candles: &[Candle], period: usize) -> Option<f64> {
    let s = atr_series(candles, period);
    s.last().copied()
}