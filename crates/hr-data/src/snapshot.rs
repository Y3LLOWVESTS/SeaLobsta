// crates/hr-data/src/snapshot.rs
use crate::CandleCache;
use hr_core::{Candle, MarketSnapshot, Quote, Timeframe};

/// Build a minimal snapshot: latest quote(mark) + latest candle per tf.
pub fn build_snapshot(
    cache: &CandleCache,
    symbols: &[String],
    epoch_secs: u64,
    focus_tf: Timeframe,
) -> MarketSnapshot {
    let mut quotes = Vec::with_capacity(symbols.len());
    let mut candles = Vec::new();

    for s in symbols {
        let mark = cache.latest_close(s, cache.base_timeframe()).unwrap_or(0.0);
        quotes.push(Quote {
            symbol: s.clone(),
            bid: mark,
            ask: mark,
            mark,
            epoch_secs,
        });

        if let Some(c) = cache.latest(s, focus_tf) {
            candles.push(c);
        }
    }

    MarketSnapshot {
        epoch_secs,
        quotes,
        candles,
    }
}

/// Helper: latest candle for symbol/tf.
pub fn latest_candle(cache: &CandleCache, symbol: &str, tf: Timeframe) -> Option<Candle> {
    cache.latest(symbol, tf)
}