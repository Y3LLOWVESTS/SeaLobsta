// crates/hr-data/src/resample.rs
use crate::candles::bucket_start;
use hr_core::{Candle, Timeframe};

/// Deterministic resample: base candles -> higher timeframe candles via bucket aggregation.
///
/// Assumptions:
/// - `base` candles are sorted by ts_epoch_secs ascending (older -> newer)
/// - base candles are all the same symbol + timeframe (we don’t strictly enforce, but expect it)
pub fn resample(base: &[Candle], target_tf: Timeframe) -> Vec<Candle> {
    if base.is_empty() {
        return vec![];
    }
    let sym = base[0].symbol.clone();

    let mut out: Vec<Candle> = Vec::new();

    let mut cur_bucket: Option<u64> = None;
    let mut o = 0.0;
    let mut h = 0.0;
    let mut l = 0.0;
    let mut c = 0.0;
    let mut v = 0.0;

    for b in base.iter() {
        let bs = bucket_start(b.ts_epoch_secs, target_tf);

        match cur_bucket {
            None => {
                cur_bucket = Some(bs);
                o = b.open;
                h = b.high;
                l = b.low;
                c = b.close;
                v = b.volume;
            }
            Some(cb) if cb == bs => {
                h = h.max(b.high);
                l = l.min(b.low);
                c = b.close;
                v += b.volume;
            }
            Some(cb) => {
                out.push(Candle {
                    symbol: sym.clone(),
                    timeframe: target_tf,
                    ts_epoch_secs: cb,
                    open: o,
                    high: h,
                    low: l,
                    close: c,
                    volume: v,
                });

                cur_bucket = Some(bs);
                o = b.open;
                h = b.high;
                l = b.low;
                c = b.close;
                v = b.volume;
            }
        }
    }

    if let Some(cb) = cur_bucket {
        out.push(Candle {
            symbol: sym,
            timeframe: target_tf,
            ts_epoch_secs: cb,
            open: o,
            high: h,
            low: l,
            close: c,
            volume: v,
        });
    }

    out
}