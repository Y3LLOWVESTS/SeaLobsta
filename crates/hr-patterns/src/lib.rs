// crates/hr-patterns/src/lib.rs

//! hr-patterns: pattern + regime analysis layer.
//!
//! Goal (v0.1): provide a single `analyze()` entrypoint the engine can call,
//! returning a coherent regime + top pattern label + confidence + why-trace.

pub mod context;
pub mod detectors;
pub mod levels;
pub mod lines;
pub mod regime;
pub mod score;
pub mod swings;

use context::PatternContext;
use hr_core::{Bias, Candle, PatternOverlay, PatternOverlayKind, Regime, Timeframe, WhyPoint};
use hr_features::FeatureSet;

/// Output of the patterns layer (engine will wrap into `PatternTop` by adding timeframe/name string).
#[derive(Debug, Clone)]
pub struct PatternResult {
    pub regime: Regime,
    pub name: &'static str,
    pub bias: Bias,
    pub confidence: f32,
    pub invalidation_hint: Option<String>,
    pub target_hint: Option<String>,
    pub overlays: Vec<PatternOverlay>,
    pub why: Vec<WhyPoint>,
}

/// Analyze candles + features and return a single "top" label + why trace.
/// This is intentionally conservative: coherent > clever.
pub fn analyze(candles: &[Candle], fs: &FeatureSet) -> PatternResult {
    let ctx = PatternContext::new(candles, fs);

    // 1) Regime
    let (regime, mut regime_why) = regime::classifier::classify(&ctx);

    // 2) Detectors (stable order, choose best normalized confidence)
    let dets = detectors::detect_all(&ctx);

    let mut best: Option<detectors::Detection> = None;
    for d in dets {
        match &best {
            None => best = Some(d),
            Some(b) => {
                if d.confidence > b.confidence {
                    best = Some(d);
                }
            }
        }
    }

    if let Some(det) = best {
        let mut why = Vec::new();
        why.append(&mut regime_why);
        why.extend(det.why);

        // Structured overlays for chart annotation (best-effort).
        // Prefer detector-provided overlays, then add any we can derive from hints/why.
        let mut overlays = det.overlays;
        overlays.extend(derive_overlays_from(&det.invalidation_hint, &det.target_hint, &why));
        dedupe_overlays(&mut overlays);

        // Standard note for operator trust.
        why.push(WhyPoint {
            short: "Pick".to_string(),
            detail: format!(
                "Selected top detector '{}' with normalized confidence {:.3}",
                det.name, det.confidence
            ),
            weight: 0.06,
        });

        return PatternResult {
            regime,
            name: det.name,
            bias: det.bias,
            confidence: det.confidence,
            invalidation_hint: det.invalidation_hint,
            target_hint: det.target_hint,
            overlays,
            why,
        };
    }

    // 3) Fallback label logic (still coherent + explainable)
    let mut why = Vec::new();
    why.append(&mut regime_why);

    // Light “operator-friendly” labels
    let close = ctx.close();
    let (rh, rl) = ctx.recent_high_low(24);
    let near_high = ((close - rh).abs() / close.max(1e-9)) < 0.0025;
    let near_low = ((close - rl).abs() / close.max(1e-9)) < 0.0025;

    let slope = ctx.fs.ema_slope_norm;
    let trend_up = slope > 0.00055;
    let trend_dn = slope < -0.00055;

    let (name, bias) = if trend_up && near_high {
        ("Trend Continuation", Bias::Bullish)
    } else if trend_dn && near_low {
        ("Trend Continuation", Bias::Bearish)
    } else if near_high {
        ("Rejection High", Bias::Bearish)
    } else if near_low {
        ("Rejection Low", Bias::Bullish)
    } else if trend_up {
        ("Uptrend", Bias::Bullish)
    } else if trend_dn {
        ("Downtrend", Bias::Bearish)
    } else {
        ("Ranging", Bias::Neutral)
    };

    // Confidence: keep conservative and explainable
    let mut conf = 0.30_f32;
    conf += score::clamp01((slope.abs() as f32) / 0.0012) * 0.25;
    conf += if near_high || near_low { 0.10 } else { 0.0 };
    conf = conf.clamp(0.10, 0.80);

    why.push(WhyPoint {
        short: "Fallback".to_string(),
        detail: format!(
            "No primary detector fired; label from slope+levels (near_high={}, near_low={})",
            near_high, near_low
        ),
        weight: 0.15,
    });

    // Baseline overlays: recent support/resistance so the operator always has something to anchor on.
    let mut overlays: Vec<PatternOverlay> = Vec::new();
    if rh.is_finite() && rh > 0.0 {
        overlays.push(PatternOverlay::hline(
            PatternOverlayKind::Level,
            format!("RES {:.4}", rh),
            rh,
        ));
    }
    if rl.is_finite() && rl > 0.0 {
        overlays.push(PatternOverlay::hline(
            PatternOverlayKind::Level,
            format!("SUP {:.4}", rl),
            rl,
        ));
    }
    dedupe_overlays(&mut overlays);

    PatternResult {
        regime,
        name,
        bias,
        confidence: conf,
        invalidation_hint: None,
        target_hint: None,
        overlays,
        why,
    }
}

/// Helper for engine: build a `PatternTop` with a timeframe attached.
pub fn to_pattern_top(tf: Timeframe, r: PatternResult) -> hr_core::PatternTop {
    hr_core::PatternTop {
        name: r.name.to_string(),
        timeframe: tf,
        bias: r.bias,
        confidence: r.confidence,
        invalidation_hint: r.invalidation_hint,
        target_hint: r.target_hint,
        overlays: r.overlays,
        why: r.why,
    }
}

fn derive_overlays_from(
    invalidation_hint: &Option<String>,
    target_hint: &Option<String>,
    why: &[WhyPoint],
) -> Vec<PatternOverlay> {
    let mut out: Vec<PatternOverlay> = Vec::new();

    // 1) Invalidation + Target from numeric hints
    if let Some(s) = invalidation_hint.as_deref() {
        if let Some(v) = first_number(s) {
            out.push(PatternOverlay::hline(
                PatternOverlayKind::Invalidation,
                format!("INV {:.4}", v),
                v,
            ));
        }
    }

    if let Some(s) = target_hint.as_deref() {
        if let Some(v) = first_number(s) {
            out.push(PatternOverlay::hline(
                PatternOverlayKind::Target,
                format!("TGT {:.4}", v),
                v,
            ));
        }
    }

    // 2) A few key levels from why-trace
    // Keep this intentionally small to avoid clutter.
    if let Some(v) = find_keyed_number(why, "neck=") {
        out.push(PatternOverlay::hline(
            PatternOverlayKind::Level,
            format!("NECK {:.4}", v),
            v,
        ));
    }
    if let Some(v) = find_keyed_number(why, "res=") {
        out.push(PatternOverlay::hline(
            PatternOverlayKind::Level,
            format!("RES {:.4}", v),
            v,
        ));
    }
    if let Some(v) = find_keyed_number(why, "sup=") {
        out.push(PatternOverlay::hline(
            PatternOverlayKind::Level,
            format!("SUP {:.4}", v),
            v,
        ));
    }

    // Bollinger bands (if present)
    if let Some(v) = find_keyed_number(why, "bb_up=") {
        out.push(PatternOverlay::hline(
            PatternOverlayKind::Guide,
            format!("BB_UP {:.4}", v),
            v,
        ));
    }
    if let Some(v) = find_keyed_number(why, "bb_lo=") {
        out.push(PatternOverlay::hline(
            PatternOverlayKind::Guide,
            format!("BB_LO {:.4}", v),
            v,
        ));
    }
    if let Some(v) = find_keyed_number(why, "mid=") {
        out.push(PatternOverlay::hline(
            PatternOverlayKind::Guide,
            format!("MID {:.4}", v),
            v,
        ));
    }

    out
}

/// FIXED dedupe:
/// - Old behavior dropped overlays that shared price even if shape differed, which
///   accidentally removes Zone/Segment pairs (EMA ZONE + EMA MID).
/// - New behavior only dedupes within the same overlay shape class (HLine/Segment/Zone).
fn dedupe_overlays(v: &mut Vec<PatternOverlay>) {
    let mut out: Vec<PatternOverlay> = Vec::with_capacity(v.len());

    'outer: for o in v.drain(..) {
        for e in &out {
            if overlays_equiv(&o, e) {
                continue 'outer;
            }
        }
        out.push(o);
        if out.len() >= 10 {
            break;
        }
    }

    *v = out;
}

fn overlays_equiv(a: &PatternOverlay, b: &PatternOverlay) -> bool {
    use PatternOverlay::*;

    match (a, b) {
        // Deduplicate any two horizontal lines at the same price (regardless of kind).
        (HLine { price: pa, .. }, HLine { price: pb, .. }) => approx_eq(*pa, *pb),

        // Segments: require same kind + same anchors (time) + same endpoints (price).
        (
            Segment {
                kind: ka,
                t0: ta0,
                p0: pa0,
                t1: ta1,
                p1: pa1,
                ..
            },
            Segment {
                kind: kb,
                t0: tb0,
                p0: pb0,
                t1: tb1,
                p1: pb1,
                ..
            },
        ) => {
            ka == kb
                && ta0 == tb0
                && ta1 == tb1
                && approx_eq(*pa0, *pb0)
                && approx_eq(*pa1, *pb1)
        }

        // Zones: require same kind + same time span + same lo/hi.
        (
            Zone {
                kind: ka,
                t0: ta0,
                t1: ta1,
                lo: la,
                hi: ha,
                ..
            },
            Zone {
                kind: kb,
                t0: tb0,
                t1: tb1,
                lo: lb,
                hi: hb,
                ..
            },
        ) => {
            ka == kb
                && ta0 == tb0
                && ta1 == tb1
                && approx_eq(*la, *lb)
                && approx_eq(*ha, *hb)
        }

        // Different shapes are NOT treated as duplicates.
        _ => false,
    }
}

fn approx_eq(a: f64, b: f64) -> bool {
    let denom = a.abs().max(b.abs()).max(1.0);
    ((a - b).abs() / denom) < 1e-6
}

fn find_keyed_number(why: &[WhyPoint], key: &str) -> Option<f64> {
    for wp in why {
        if let Some(i) = wp.detail.find(key) {
            let s = &wp.detail[i + key.len()..];
            if let Some(v) = first_number(s) {
                return Some(v);
            }
        }
    }
    None
}

/// Extract first floating number from a string.
fn first_number(s: &str) -> Option<f64> {
    let mut buf = String::new();
    let mut started = false;

    for ch in s.chars() {
        let ok = ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == '+' || ch == 'e' || ch == 'E';
        if ok {
            started = true;
            buf.push(ch);
        } else if started {
            break;
        }
    }

    if !started {
        return None;
    }
    buf.parse::<f64>().ok()
}