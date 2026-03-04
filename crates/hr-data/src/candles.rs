// crates/hr-data/src/candles.rs
use hr_core::{Candle, Timeframe};

pub fn bucket_start(ts_epoch_secs: u64, tf: Timeframe) -> u64 {
    let w = tf.secs().max(1);
    (ts_epoch_secs / w) * w
}

/// Build a candle with sane OHLC ordering.
pub fn make_candle(
    symbol: &str,
    tf: Timeframe,
    bucket_ts: u64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
) -> Candle {
    let mut h = high.max(open).max(close);
    let mut l = low.min(open).min(close);
    if l <= 0.0 {
        l = 0.0001;
    }
    if h < l {
        h = l;
    }
    Candle {
        symbol: symbol.to_string(),
        timeframe: tf,
        ts_epoch_secs: bucket_ts,
        open,
        high: h,
        low: l,
        close,
        volume: volume.max(0.0),
    }
}