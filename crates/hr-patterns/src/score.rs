// crates/hr-patterns/src/score.rs

/// Central scoring + normalization utilities.
///
/// Philosophy:
/// - Detectors output a **raw score** in [0,1] representing "how strongly the geometry/evidence matches".
/// - We then map that raw score through a detector-specific calibration into a **confidence**.
/// - This prevents detectors from "winning" by using a bigger number range.

/// Clamp to [0,1]
#[inline]
pub fn clamp01(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else if x < 0.0 {
        0.0
    } else if x > 1.0 {
        1.0
    } else {
        x
    }
}

/// Confidence calibration for a detector.
///
/// `lo/hi` define the output confidence range.
/// `gamma` controls curve shape:
/// - gamma > 1: conservative (needs strong raw score to get high confidence)
/// - gamma < 1: aggressive (raw score ramps confidence quickly)
#[derive(Debug, Clone, Copy)]
pub struct Calibration {
    pub lo: f32,
    pub hi: f32,
    pub gamma: f32,
}

impl Calibration {
    pub const fn new(lo: f32, hi: f32, gamma: f32) -> Self {
        Self { lo, hi, gamma }
    }
}

/// Sensible defaults:
/// - lo=0.35: below this is basically "interesting but not tradeable"
/// - hi=0.92: keep headroom for real confluence later
/// - gamma=1.6: conservative
pub const CAL_DEFAULT: Calibration = Calibration {
    lo: 0.35,
    hi: 0.92,
    gamma: 1.6,
};

/// Map raw score [0,1] -> confidence (also clamped to sane bounds).
#[inline]
pub fn conf_from_raw(raw01: f32, cal: Calibration) -> f32 {
    let r = clamp01(raw01);
    let g = if cal.gamma.is_finite() && cal.gamma > 0.0 {
        cal.gamma
    } else {
        1.0
    };

    let shaped = r.powf(g); // conservative if gamma>1
    (cal.lo + (cal.hi - cal.lo) * shaped).clamp(0.01, 0.99)
}

/// A tiny helper to make "evidence component" math readable.
/// Returns a clamped value in [0,1].
#[inline]
pub fn w01(x: f32) -> f32 {
    clamp01(x)
}

/// Weighted sum of components, safely normalized to [0,1].
/// - Any NaNs become 0.
/// - If total weight is 0, returns 0.
pub fn weighted01(terms: &[(f32, f32)]) -> f32 {
    let mut num = 0.0f32;
    let mut den = 0.0f32;

    for (w, v) in terms {
        let w = if w.is_finite() && *w > 0.0 { *w } else { 0.0 };
        let v = if v.is_finite() { clamp01(*v) } else { 0.0 };
        num += w * v;
        den += w;
    }

    if den <= 0.0 {
        0.0
    } else {
        clamp01(num / den)
    }
}