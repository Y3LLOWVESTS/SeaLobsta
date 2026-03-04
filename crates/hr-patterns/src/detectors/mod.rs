// crates/hr-patterns/src/detectors/mod.rs

use crate::context::PatternContext;
use crate::score::{conf_from_raw, Calibration, CAL_DEFAULT};
use hr_core::{Bias, PatternOverlay, WhyPoint};

pub mod breakout_retest;
pub mod range_rejection;

pub mod candlesticks;
pub mod channel_wedge;
pub mod double_top_bottom;
pub mod head_shoulders;
pub mod triangle;

// NEW detectors (top-signal additions)
pub mod bb_squeeze;
pub mod ema_pullback;
pub mod inside_bar;
pub mod rsi_divergence;
pub mod sweep_reclaim;

/// Common detector output type.
///
/// IMPORTANT:
/// - `raw_score` is the detector's strength-of-match signal in [0,1].
/// - `calibration` maps raw_score -> final confidence so all detectors compete fairly.
#[derive(Debug, Clone)]
pub struct Detection {
    pub name: &'static str,
    pub bias: Bias,

    /// Raw match score in [0,1] (detector-local).
    pub raw_score: f32,

    /// Calibration to normalize into a confidence comparable across detectors.
    pub calibration: Calibration,

    /// Final normalized confidence in [0,1] (derived from raw_score + calibration).
    pub confidence: f32,

    pub invalidation_hint: Option<String>,
    pub target_hint: Option<String>,

    /// Structured overlay levels for chart annotation (best-effort).
    pub overlays: Vec<PatternOverlay>,

    pub why: Vec<WhyPoint>,
}

impl Detection {
    /// Construct a detection and compute normalized confidence.
    pub fn from_raw(
        name: &'static str,
        bias: Bias,
        raw_score: f32,
        calibration: Calibration,
        invalidation_hint: Option<String>,
        target_hint: Option<String>,
        mut why: Vec<WhyPoint>,
    ) -> Self {
        let conf = conf_from_raw(raw_score, calibration);

        // Standardized trace point so operator can compare detectors.
        why.push(WhyPoint {
            short: "Score".to_string(),
            detail: format!(
                "raw_score={:.3} -> conf={:.3} (lo={:.2}, hi={:.2}, gamma={:.2})",
                raw_score, conf, calibration.lo, calibration.hi, calibration.gamma
            ),
            weight: 0.08,
        });

        Self {
            name,
            bias,
            raw_score,
            calibration,
            confidence: conf,
            invalidation_hint,
            target_hint,
            overlays: Vec::new(),
            why,
        }
    }

    /// Compatibility helper: if an older detector only has a confidence, treat it as raw score.
    /// Useful for incremental migration of new detectors.
    pub fn from_legacy_conf(
        name: &'static str,
        bias: Bias,
        legacy_conf: f32,
        invalidation_hint: Option<String>,
        target_hint: Option<String>,
        why: Vec<WhyPoint>,
    ) -> Self {
        Self::from_raw(name, bias, legacy_conf, CAL_DEFAULT, invalidation_hint, target_hint, why)
    }
}

/// Run all detectors in a stable order.
/// Detectors should be conservative; returning `None` is the default.
pub fn detect_all(ctx: &PatternContext) -> Vec<Detection> {
    let mut out = Vec::new();

    // Candlesticks first (fast + common).
    // Candlesticks is a *suite* and can emit multiple detections; we let them compete
    // against each other and the rest of the registry via normalized confidence.
    out.extend(candlesticks::detect_all(ctx));

    if let Some(d) = breakout_retest::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = range_rejection::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = ema_pullback::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = bb_squeeze::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = inside_bar::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = rsi_divergence::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = sweep_reclaim::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = double_top_bottom::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = head_shoulders::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = triangle::detect(ctx) {
        out.push(d);
    }

    if let Some(d) = channel_wedge::detect(ctx) {
        out.push(d);
    }

    out
}