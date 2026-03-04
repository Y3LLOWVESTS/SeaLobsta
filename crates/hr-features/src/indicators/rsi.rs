// crates/hr-features/src/indicators/rsi.rs

/// Wilder RSI (0..100). Returns the last RSI value.
pub fn rsi_last(prices: &[f64], period: usize) -> Option<f64> {
    let p = period.max(1);

    if prices.len() < p + 1 {
        return None;
    }

    // Initial averages over first `p` deltas
    let mut gain_sum = 0.0f64;
    let mut loss_sum = 0.0f64;

    for i in 1..=p {
        let d = prices[i] - prices[i - 1];
        if d >= 0.0 {
            gain_sum += d;
        } else {
            loss_sum += -d;
        }
    }

    let mut avg_gain = gain_sum / (p as f64);
    let mut avg_loss = loss_sum / (p as f64);

    // Wilder smoothing over remaining deltas
    for i in (p + 1)..prices.len() {
        let d = prices[i] - prices[i - 1];
        let gain = if d > 0.0 { d } else { 0.0 };
        let loss = if d < 0.0 { -d } else { 0.0 };

        avg_gain = ((avg_gain * ((p - 1) as f64)) + gain) / (p as f64);
        avg_loss = ((avg_loss * ((p - 1) as f64)) + loss) / (p as f64);
    }

    Some(rsi_from_avgs(avg_gain, avg_loss))
}

/// Wilder RSI series aligned to `prices` length.
/// - If there isn't enough history, returns a Vec of zeros.
/// - Otherwise, returns RSI values for every index; early values are forward-filled.
pub fn rsi_series(prices: &[f64], period: usize) -> Vec<f64> {
    let n = prices.len();
    if n == 0 {
        return vec![];
    }

    let p = period.max(1);
    let mut out = vec![0.0f64; n];

    if n < p + 1 {
        return out;
    }

    // Initial averages over first `p` deltas
    let mut gain_sum = 0.0f64;
    let mut loss_sum = 0.0f64;

    for i in 1..=p {
        let d = prices[i] - prices[i - 1];
        if d >= 0.0 {
            gain_sum += d;
        } else {
            loss_sum += -d;
        }
    }

    let mut avg_gain = gain_sum / (p as f64);
    let mut avg_loss = loss_sum / (p as f64);

    // First computed RSI lands at index p
    out[p] = rsi_from_avgs(avg_gain, avg_loss);

    // Wilder smoothing for subsequent points
    for i in (p + 1)..n {
        let d = prices[i] - prices[i - 1];
        let gain = if d > 0.0 { d } else { 0.0 };
        let loss = if d < 0.0 { -d } else { 0.0 };

        avg_gain = ((avg_gain * ((p - 1) as f64)) + gain) / (p as f64);
        avg_loss = ((avg_loss * ((p - 1) as f64)) + loss) / (p as f64);

        out[i] = rsi_from_avgs(avg_gain, avg_loss);
    }

    // Forward-fill leading zeros for convenience (keeps charts/pivots simple)
    let first = out[p];
    for v in out.iter_mut().take(p) {
        *v = first;
    }

    out
}

#[inline]
fn rsi_from_avgs(avg_gain: f64, avg_loss: f64) -> f64 {
    if avg_loss.abs() < 1e-12 {
        return 100.0;
    }
    let rs = avg_gain / avg_loss;
    let rsi = 100.0 - (100.0 / (1.0 + rs));
    rsi.clamp(0.0, 100.0)
}