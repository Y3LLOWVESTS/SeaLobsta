// crates/hr-data/src/synthetic.rs
use crate::candles::{bucket_start, make_candle};
use crate::CandleCache;
use hr_core::Timeframe;
use rand::Rng;
use std::collections::BTreeMap;

/// A deterministic synthetic candle generator:
/// - per symbol, maintains last close + regime params (drift/vol)
/// - emits one base candle when sim-time crosses the next bucket boundary
#[derive(Debug, Clone)]
pub struct MarketSim {
    pub base_tf: Timeframe,
    pub last_close: BTreeMap<String, f64>,
    pub next_bucket_ts: BTreeMap<String, u64>,
    pub drift_per_candle: BTreeMap<String, f64>,
    pub vol_per_candle: BTreeMap<String, f64>,
    pub vol_base: BTreeMap<String, f64>,
}

impl MarketSim {
    pub fn new(base_tf: Timeframe, symbols: &[String]) -> Self {
        let mut sim = Self {
            base_tf,
            last_close: BTreeMap::new(),
            next_bucket_ts: BTreeMap::new(),
            drift_per_candle: BTreeMap::new(),
            vol_per_candle: BTreeMap::new(),
            vol_base: BTreeMap::new(),
        };

        for s in symbols {
            let (px, drift, vol, vbase) = defaults_for_symbol(s);
            sim.last_close.insert(s.clone(), px);
            sim.drift_per_candle.insert(s.clone(), drift);
            sim.vol_per_candle.insert(s.clone(), vol);
            sim.vol_base.insert(s.clone(), vbase);

            // IMPORTANT:
            // Do NOT initialize to 0 or we'll try to backfill candles from 1970 on first step.
            // We'll initialize lazily in `step()` once we know the current bucket.
            sim.next_bucket_ts.insert(s.clone(), 0);
        }

        sim
    }

    /// Step the market forward to `sim_epoch_secs` (accelerated sim time).
    /// Emits new base candles into the cache when a bucket completes.
    pub fn step<R: Rng>(
        &mut self,
        rng: &mut R,
        cache: &mut CandleCache,
        symbols: &[String],
        sim_epoch_secs: u64,
    ) {
        let tf = self.base_tf;
        let cur_bucket = bucket_start(sim_epoch_secs, tf);

        for sym in symbols {
            // Lazily snap the next bucket to "now" on first run (prevents massive backfill).
            let nb = self.next_bucket_ts.entry(sym.clone()).or_insert(0);
            if *nb == 0 {
                *nb = cur_bucket;
            } else if *nb + tf.secs() * 10_000 < cur_bucket {
                // If time jumps wildly forward (debug/replay), snap rather than backfill forever.
                *nb = cur_bucket;
            }

            // Emit 1 candle per bucket crossed (normally 0 or 1).
            while *nb <= cur_bucket {
                let bucket_ts = *nb;

                let prev = *self.last_close.get(sym).unwrap_or(&100.0);
                let drift = *self.drift_per_candle.get(sym).unwrap_or(&0.0);
                let vol = *self.vol_per_candle.get(sym).unwrap_or(&0.002);
                let vbase = *self.vol_base.get(sym).unwrap_or(&1000.0);

                // return model: drift + noise
                let shock = rng.gen_range(-1.0..1.0) * vol;
                let ret = drift + shock;
                let close = (prev * (1.0 + ret)).max(0.0001);

                // wick model
                let wick = (rng.gen_range(0.25..1.25) * vol.abs()).max(0.000_001);
                let open = prev;
                let mut high = open.max(close) * (1.0 + wick);
                let mut low = open.min(close) * (1.0 - wick);
                if low <= 0.0 {
                    low = 0.0001;
                }
                if high < low {
                    high = low;
                }

                // volume: base * (1 + noise)
                let v = (vbase * (1.0 + rng.gen_range(-0.35..0.35))).max(0.0);

                let c = make_candle(sym, tf, bucket_ts, open, high, low, close, v);
                self.last_close.insert(sym.clone(), close);

                cache.push_base_and_refresh(c);

                *nb = nb.saturating_add(tf.secs());
            }
        }
    }
}

fn defaults_for_symbol(sym: &str) -> (f64, f64, f64, f64) {
    match sym {
        "BTC-USD" => (65000.0, 0.00015, 0.0022, 1200.0),
        "ETH-USD" => (3800.0, 0.00018, 0.0030, 1500.0),
        "SOL-USD" => (110.0, 0.00025, 0.0060, 2200.0),
        "DOGE-USD" => (0.16, 0.00035, 0.0100, 3000.0),
        "AVAX-USD" => (34.0, 0.00022, 0.0065, 2100.0),
        "LINK-USD" => (16.0, 0.00020, 0.0050, 1800.0),
        _ => (100.0, 0.00010, 0.0040, 1000.0),
    }
}