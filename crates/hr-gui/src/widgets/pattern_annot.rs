// crates/hr-gui/src/widgets/pattern_annot.rs

use crate::widgets::candle_plot::{LineKind, PlotBuilder};
use hr_core::{Candle, PatternOverlay, PatternOverlayKind, PatternTop, WhyPoint};

/// Add “pattern overlays” to the chart.
///
/// What it draws (when it can):
/// - Target line (green) from `PatternTop.target_hint` if it contains a numeric price
/// - Invalidation line (red) from `PatternTop.invalidation_hint` if it contains a numeric price
/// - Key levels pulled from Why-trace (neckline / level / support / resistance / bb bands), limited to a few so it doesn't clutter.
///
/// This is deliberately best-effort:
/// - if a hint has no number (e.g. "break prior swing"), we won't guess
/// - if Why-trace contains structured numbers, we use those
pub fn add(p: &mut PlotBuilder, candles: &[Candle], pat: &PatternTop) {
    if candles.len() < 2 {
        return;
    }

    let t0 = candles.first().unwrap().ts_epoch_secs;
    let t1 = candles.last().unwrap().ts_epoch_secs.max(t0 + 1);

    // 0) Prefer structured overlays produced by the patterns layer (best contract).
    if !pat.overlays.is_empty() {
        for ov in pat.overlays.iter() {
            match ov {
                PatternOverlay::HLine { kind, label, price } => {
                    p.hline(map_kind(*kind), label.clone(), t0, t1, *price);
                }
                PatternOverlay::Segment {
                    kind,
                    label,
                    t0: st0,
                    p0,
                    t1: st1,
                    p1,
                } => {
                    p.segment_kind(map_kind(*kind), label.clone(), *st0, *p0, *st1, *p1);
                }
                PatternOverlay::Zone {
                    kind,
                    label,
                    t0: zt0,
                    t1: zt1,
                    lo,
                    hi,
                } => {
                    p.zone(map_kind(*kind), label.clone(), *zt0, *zt1, *lo, *hi);
                }
            }
        }
        return;
    }

    // 1) Target + Invalidation (prefer explicit numeric hints)
    if let Some(inv_s) = pat.invalidation_hint.as_deref() {
        if let Some(inv) = first_number(inv_s) {
            p.hline(
                LineKind::Invalidation,
                format!("INV {}", fmt_price(inv)),
                t0,
                t1,
                inv,
            );
        }
    }

    if let Some(tgt_s) = pat.target_hint.as_deref() {
        if let Some(tgt) = first_number(tgt_s) {
            p.hline(LineKind::Target, format!("TGT {}", fmt_price(tgt)), t0, t1, tgt);
        }
    }

    // 2) Pull a few “key levels” out of the why trace
    // Priority order (keep this small):
    let mut levels: Vec<(LineKind, String, f64)> = Vec::new();

    // Neckline / explicit level
    if let Some(v) = find_keyed_number(&pat.why, "neck=") {
        levels.push((LineKind::Level, format!("NECK {}", fmt_price(v)), v));
    }

    // Breakout/retest level lines usually include "... vs level {x}" or "breakout above {x}"
    if let Some(v) = find_levelish_number(&pat.why) {
        levels.push((LineKind::Level, format!("LEVEL {}", fmt_price(v)), v));
    }

    // Bollinger band guide lines (if present)
    if let Some(v) = find_keyed_number(&pat.why, "bb_mid=") {
        levels.push((LineKind::Guide, format!("BBMID {}", fmt_price(v)), v));
    }
    if let Some(v) = find_keyed_number(&pat.why, "bb_up=") {
        levels.push((LineKind::Guide, format!("BBUP {}", fmt_price(v)), v));
    }
    if let Some(v) = find_keyed_number(&pat.why, "bb_lo=") {
        levels.push((LineKind::Guide, format!("BBLO {}", fmt_price(v)), v));
    }

    // Support / Resistance
    if let Some(v) = find_keyed_number(&pat.why, "sup=") {
        levels.push((LineKind::Level, format!("SUP {}", fmt_price(v)), v));
    }
    if let Some(v) = find_keyed_number(&pat.why, "res=") {
        levels.push((LineKind::Level, format!("RES {}", fmt_price(v)), v));
    }

    // Draw up to a few, de-dupe by price
    levels.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut used: Vec<f64> = Vec::new();
    for (k, label, price) in levels.into_iter().take(6) {
        if used
            .iter()
            .any(|x| ((x - price).abs() / price.abs().max(1.0)) < 1e-6)
        {
            continue;
        }
        used.push(price);
        p.hline(k, label, t0, t1, price);
    }
}

fn map_kind(k: PatternOverlayKind) -> LineKind {
    match k {
        PatternOverlayKind::Target => LineKind::Target,
        PatternOverlayKind::Invalidation => LineKind::Invalidation,
        PatternOverlayKind::Guide => LineKind::Guide,
        PatternOverlayKind::Level => LineKind::Level,
    }
}

fn fmt_price(p: f64) -> String {
    let ap = p.abs();
    if ap >= 10_000.0 {
        format!("{:.2}", p)
    } else if ap >= 100.0 {
        format!("{:.3}", p)
    } else if ap >= 1.0 {
        format!("{:.4}", p)
    } else {
        format!("{:.6}", p)
    }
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

/// Try to find a “level-ish” number in the why trace.
/// This is a heuristic fallback (old journals).
fn find_levelish_number(why: &[WhyPoint]) -> Option<f64> {
    for wp in why {
        let s = wp.detail.as_str();
        // common words used by detectors
        if s.contains("level") || s.contains("break") || s.contains("retest") {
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