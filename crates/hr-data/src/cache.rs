// crates/hr-data/src/cache.rs
use crate::resample;
use hr_core::{Candle, Timeframe};
use std::collections::{BTreeMap, VecDeque};

/// Rolling candle storage per symbol + timeframe.
#[derive(Debug, Clone)]
pub struct CandleCache {
    // symbol -> timeframe -> deque (oldest->newest)
    inner: BTreeMap<String, BTreeMap<Timeframe, VecDeque<Candle>>>,
    /// retention per timeframe (number of candles)
    retention: BTreeMap<Timeframe, usize>,
    /// base timeframe used as source
    base_tf: Timeframe,
}

impl CandleCache {
    pub fn new(base_tf: Timeframe) -> Self {
        let mut retention = BTreeMap::new();
        // keep more for lower frames, less for higher
        retention.insert(Timeframe::S15, 1200); // ~5 hours @ 15s if sim-time is real-ish
        retention.insert(Timeframe::M1, 2000);
        retention.insert(Timeframe::M5, 2000);
        retention.insert(Timeframe::M15, 1500);
        retention.insert(Timeframe::H1, 1000);
        retention.insert(Timeframe::H4, 800);
        retention.insert(Timeframe::D1, 400);

        Self {
            inner: BTreeMap::new(),
            retention,
            base_tf,
        }
    }

    pub fn base_timeframe(&self) -> Timeframe {
        self.base_tf
    }

    pub fn set_retention(&mut self, tf: Timeframe, n: usize) {
        self.retention.insert(tf, n.max(1));
    }

    fn cap_for(&self, tf: Timeframe) -> usize {
        *self.retention.get(&tf).unwrap_or(&1000)
    }

    /// Push one base candle and refresh derived timeframes by resampling.
    pub fn push_base_and_refresh(&mut self, candle: Candle) {
        let sym = candle.symbol.clone();

        // Precompute caps *before* taking mutable borrows into self.inner
        let base_tf = self.base_tf;
        let base_cap = self.cap_for(base_tf);

        // Also precompute caps for all other tfs to avoid borrowing self during the mutable phase
        let mut tf_caps: Vec<(Timeframe, usize)> = Vec::new();
        for tf in Timeframe::ALL.iter().copied() {
            if tf == base_tf {
                continue;
            }
            tf_caps.push((tf, self.cap_for(tf)));
        }

        let sym_map = self.inner.entry(sym.clone()).or_default();

        // Push into base deque
        let base_q = sym_map.entry(base_tf).or_insert_with(VecDeque::new);
        base_q.push_back(candle);

        // cap base
        while base_q.len() > base_cap {
            base_q.pop_front();
        }

        // resample base -> higher timeframes
        let base_vec: Vec<Candle> = base_q.iter().cloned().collect();
        for (tf, cap) in tf_caps {
            let derived = resample(&base_vec, tf);
            let q = sym_map.entry(tf).or_insert_with(VecDeque::new);
            q.clear();
            for c in derived {
                q.push_back(c);
            }
            while q.len() > cap {
                q.pop_front();
            }
        }
    }

    /// Get candles (oldest->newest) for symbol/tf.
    pub fn get(&self, symbol: &str, tf: Timeframe) -> Vec<Candle> {
        self.inner
            .get(symbol)
            .and_then(|m| m.get(&tf))
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn latest(&self, symbol: &str, tf: Timeframe) -> Option<Candle> {
        self.inner
            .get(symbol)
            .and_then(|m| m.get(&tf))
            .and_then(|q| q.back().cloned())
    }

    pub fn latest_close(&self, symbol: &str, tf: Timeframe) -> Option<f64> {
        self.latest(symbol, tf).map(|c| c.close)
    }
}