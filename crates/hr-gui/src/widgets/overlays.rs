// crates/hr-gui/src/widgets/overlays.rs

use hr_core::Candle;

/// EMA line as (ts, price) points.
pub fn ema_line(candles: &[Candle], period: usize) -> Vec<(u64, f64)> {
    if candles.is_empty() || period < 2 {
        return vec![];
    }

    let alpha = 2.0 / ((period as f64) + 1.0);

    let mut out: Vec<(u64, f64)> = Vec::with_capacity(candles.len());
    let mut ema = candles[0].close;

    for c in candles {
        ema = (alpha * c.close) + ((1.0 - alpha) * ema);
        out.push((c.ts_epoch_secs, ema));
    }

    out
}