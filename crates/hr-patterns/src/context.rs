// crates/hr-patterns/src/context.rs

use hr_core::Candle;
use hr_features::FeatureSet;

/// Shared analysis context passed into regime + detectors.
/// Keep this lightweight and allocation-averse.
#[derive(Debug, Clone)]
pub struct PatternContext<'a> {
    pub candles: &'a [Candle],
    pub fs: &'a FeatureSet,
}

impl<'a> PatternContext<'a> {
    pub fn new(candles: &'a [Candle], fs: &'a FeatureSet) -> Self {
        Self { candles, fs }
    }

    #[inline]
    pub fn close(&self) -> f64 {
        self.fs.close.max(1e-9)
    }

    #[inline]
    pub fn atr(&self) -> f64 {
        self.fs.atr.max(0.0)
    }

    #[inline]
    pub fn atr_pct(&self) -> f64 {
        self.fs.atr_pct.max(0.0)
    }

    #[inline]
    pub fn slope(&self) -> f64 {
        self.fs.ema_slope_norm
    }

    // -----------------------------
    // Candle shape helpers
    // -----------------------------
    #[inline]
    pub fn body_of(c: &Candle) -> f64 {
        (c.close - c.open).abs().max(0.0)
    }

    #[inline]
    pub fn range_of(c: &Candle) -> f64 {
        (c.high - c.low).abs().max(0.0)
    }

    #[inline]
    pub fn upper_wick_of(c: &Candle) -> f64 {
        let top = c.open.max(c.close);
        (c.high - top).max(0.0)
    }

    #[inline]
    pub fn lower_wick_of(c: &Candle) -> f64 {
        let bot = c.open.min(c.close);
        (bot - c.low).max(0.0)
    }

    #[inline]
    pub fn is_bull(c: &Candle) -> bool {
        c.close >= c.open
    }

    #[inline]
    pub fn is_bear(c: &Candle) -> bool {
        c.close < c.open
    }

    /// Recent high/low over last `lookback` candles (uses highs/lows).
    pub fn recent_high_low(&self, lookback: usize) -> (f64, f64) {
        let n = self.candles.len();
        if n == 0 {
            return (0.0, 0.0);
        }
        let start = n.saturating_sub(lookback.max(1));
        let mut hi = f64::MIN;
        let mut lo = f64::MAX;
        for c in &self.candles[start..] {
            hi = hi.max(c.high);
            lo = lo.min(c.low);
        }
        (hi, lo)
    }

    /// Max high excluding the last `exclude_last` candles.
    pub fn prior_resistance(&self, lookback: usize, exclude_last: usize) -> Option<f64> {
        let n = self.candles.len();
        if n < 3 {
            return None;
        }
        let end = n.saturating_sub(exclude_last.min(n));
        if end == 0 {
            return None;
        }
        let start = end.saturating_sub(lookback.max(1));
        let mut hi = f64::MIN;
        for c in &self.candles[start..end] {
            hi = hi.max(c.high);
        }
        if hi == f64::MIN {
            None
        } else {
            Some(hi)
        }
    }

    /// Min low excluding the last `exclude_last` candles.
    pub fn prior_support(&self, lookback: usize, exclude_last: usize) -> Option<f64> {
        let n = self.candles.len();
        if n < 3 {
            return None;
        }
        let end = n.saturating_sub(exclude_last.min(n));
        if end == 0 {
            return None;
        }
        let start = end.saturating_sub(lookback.max(1));
        let mut lo = f64::MAX;
        for c in &self.candles[start..end] {
            lo = lo.min(c.low);
        }
        if lo == f64::MAX {
            None
        } else {
            Some(lo)
        }
    }

    pub fn last(&self) -> Option<&Candle> {
        self.candles.last()
    }

    pub fn prev(&self, back: usize) -> Option<&Candle> {
        if back == 0 {
            return self.last();
        }
        let n = self.candles.len();
        if n <= back {
            return None;
        }
        self.candles.get(n - 1 - back)
    }

    // -----------------------------
    // Pivot extraction (simple fractal pivots)
    // -----------------------------
    pub fn pivot_highs(&self, lookback: usize, left_right: usize) -> Vec<(usize, f64)> {
        let n = self.candles.len();
        if n < 5 {
            return vec![];
        }
        let lr = left_right.max(1);
        let need = (2 * lr + 1).max(3);
        let lb = lookback.max(need).min(n);
        let start = n - lb;
        let end = n;

        if end <= start + 2 * lr {
            return vec![];
        }

        let mut out = Vec::new();
        for i in (start + lr)..(end - lr) {
            let h = self.candles[i].high;
            let mut is_pivot = true;
            for j in (i - lr)..=(i + lr) {
                if j == i {
                    continue;
                }
                if self.candles[j].high >= h {
                    is_pivot = false;
                    break;
                }
            }
            if is_pivot {
                out.push((i, h));
            }
        }
        out
    }

    pub fn pivot_lows(&self, lookback: usize, left_right: usize) -> Vec<(usize, f64)> {
        let n = self.candles.len();
        if n < 5 {
            return vec![];
        }
        let lr = left_right.max(1);
        let need = (2 * lr + 1).max(3);
        let lb = lookback.max(need).min(n);
        let start = n - lb;
        let end = n;

        if end <= start + 2 * lr {
            return vec![];
        }

        let mut out = Vec::new();
        for i in (start + lr)..(end - lr) {
            let l = self.candles[i].low;
            let mut is_pivot = true;
            for j in (i - lr)..=(i + lr) {
                if j == i {
                    continue;
                }
                if self.candles[j].low <= l {
                    is_pivot = false;
                    break;
                }
            }
            if is_pivot {
                out.push((i, l));
            }
        }
        out
    }
}