// crates/hr-patterns/src/detectors/channel_wedge.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

/// Wedge breakout detector (Rising Wedge bearish, Falling Wedge bullish).
/// Conservative: requires a breakout on the last close.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 90 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    let lookback = 180usize.min(n);
    let lr = 2usize;

    let highs = ctx.pivot_highs(lookback, lr);
    let lows = ctx.pivot_lows(lookback, lr);

    if highs.len() < 4 || lows.len() < 4 {
        return None;
    }

    let last = ctx.last()?;
    let close = last.close;

    // Use last two pivot highs/lows for slope estimates
    let (h1i, h1) = highs[highs.len() - 2];
    let (h2i, h2) = highs[highs.len() - 1];
    let (l1i, l1) = lows[lows.len() - 2];
    let (l2i, l2) = lows[lows.len() - 1];

    let dh = h2 - h1;
    let dl = l2 - l1;

    let dt_h = (h2i as f64 - h1i as f64).max(1.0);
    let dt_l = (l2i as f64 - l1i as f64).max(1.0);

    let slope_h = dh / dt_h;
    let slope_l = dl / dt_l;

    // Range narrowing proxy (compare early vs late range)
    let (rh, rl) = ctx.recent_high_low(lookback);
    let range = (rh - rl).abs().max(1e-12);

    // Bounds (approx): recent pivots
    let res = h2.max(h1);
    let sup = l2.min(l1);

    // Breakout thresholds
    let up_break = close >= res + 0.12 * atr;
    let dn_break = close <= sup - 0.12 * atr;

    // Rising wedge: both slopes up, but lows rising faster than highs => narrowing upward wedge (bearish on break down)
    let rising_wedge = slope_h > 0.0 && slope_l > 0.0 && slope_l > slope_h * 1.05;

    // Falling wedge: both slopes down, but highs falling faster than lows => narrowing downward wedge (bullish on break up)
    let falling_wedge = slope_h < 0.0 && slope_l < 0.0 && slope_h < slope_l * 1.05;

    let cal = Calibration::new(0.44, 0.90, 1.85);

    // Anchor times for overlay segments
    let t_h1 = ctx.candles.get(h1i)?.ts_epoch_secs;
    let t_h2 = ctx.candles.get(h2i)?.ts_epoch_secs;
    let t_l1 = ctx.candles.get(l1i)?.ts_epoch_secs;
    let t_l2 = ctx.candles.get(l2i)?.ts_epoch_secs;
    let t0 = t_h1.min(t_l1);
    let t1 = last.ts_epoch_secs + last.timeframe.secs();

    let z_lo = sup.min(res);
    let z_hi = sup.max(res);

    if rising_wedge && dn_break {
        let break_strength = ((sup - close) / atr) as f32;
        let raw = score_wedge_raw(ctx, range, break_strength);

        let inv_p = sup + 0.75 * atr;
        let tgt_p = close - 2.0 * atr;
        let cone_t1 = last.ts_epoch_secs + (last.timeframe.secs() * 8);
        let cone_lo = close - 2.35 * atr;
        let cone_hi = close - 1.65 * atr;

        let mut why = Vec::new();
        why.push(WhyPoint {
            short: "Wedge".to_string(),
            detail: format!(
                "rising wedge: slope_h={:.6} slope_l={:.6} (l>h), break down",
                slope_h, slope_l
            ),
            weight: 0.16,
        });
        why.push(WhyPoint {
            short: "Levels".to_string(),
            detail: format!("sup={:.4} res={:.4}", sup, res),
            weight: 0.10,
        });

        let mut det = Detection::from_raw(
            "Rising Wedge",
            Bias::Bearish,
            raw,
            cal,
            Some(format!("Invalidate > {:.4}", inv_p)),
            Some(format!("Target ~ {:.4}", tgt_p)),
            why,
        );

        det.overlays = vec![
            // NOTE: wedge boundaries are structural => Level (so they show with Level toggle)
            PatternOverlay::segment(PatternOverlayKind::Level, "WEDGE_UP".to_string(), t_h1, h1, t_h2, h2),
            PatternOverlay::segment(PatternOverlayKind::Level, "WEDGE_LO".to_string(), t_l1, l1, t_l2, l2),
            PatternOverlay::zone(PatternOverlayKind::Guide, "WEDGE".to_string(), t0, t1, z_lo, z_hi),
            PatternOverlay::hline(PatternOverlayKind::Level, format!("RES {:.4}", res), res),
            PatternOverlay::hline(PatternOverlayKind::Level, format!("SUP {:.4}", sup), sup),
            PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv_p), inv_p),
            PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt_p), tgt_p),
            PatternOverlay::cone(
                PatternOverlayKind::Target,
                format!("TGT CONE {:.4}..{:.4}", cone_lo.min(cone_hi), cone_lo.max(cone_hi)),
                last.ts_epoch_secs,
                close,
                cone_t1,
                cone_lo.min(cone_hi),
                cone_lo.max(cone_hi),
            ),
        ];

        return Some(det);
    }

    if falling_wedge && up_break {
        let break_strength = ((close - res) / atr) as f32;
        let raw = score_wedge_raw(ctx, range, break_strength);

        let inv_p = res - 0.75 * atr;
        let tgt_p = close + 2.0 * atr;
        let cone_t1 = last.ts_epoch_secs + (last.timeframe.secs() * 8);
        let cone_lo = close + 1.65 * atr;
        let cone_hi = close + 2.35 * atr;

        let mut why = Vec::new();
        why.push(WhyPoint {
            short: "Wedge".to_string(),
            detail: format!(
                "falling wedge: slope_h={:.6} slope_l={:.6} (h more neg), break up",
                slope_h, slope_l
            ),
            weight: 0.16,
        });
        why.push(WhyPoint {
            short: "Levels".to_string(),
            detail: format!("sup={:.4} res={:.4}", sup, res),
            weight: 0.10,
        });

        let mut det = Detection::from_raw(
            "Falling Wedge",
            Bias::Bullish,
            raw,
            cal,
            Some(format!("Invalidate < {:.4}", inv_p)),
            Some(format!("Target ~ {:.4}", tgt_p)),
            why,
        );

        det.overlays = vec![
            // NOTE: wedge boundaries are structural => Level (so they show with Level toggle)
            PatternOverlay::segment(PatternOverlayKind::Level, "WEDGE_UP".to_string(), t_h1, h1, t_h2, h2),
            PatternOverlay::segment(PatternOverlayKind::Level, "WEDGE_LO".to_string(), t_l1, l1, t_l2, l2),
            PatternOverlay::zone(PatternOverlayKind::Guide, "WEDGE".to_string(), t0, t1, z_lo, z_hi),
            PatternOverlay::hline(PatternOverlayKind::Level, format!("RES {:.4}", res), res),
            PatternOverlay::hline(PatternOverlayKind::Level, format!("SUP {:.4}", sup), sup),
            PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv_p), inv_p),
            PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt_p), tgt_p),
            PatternOverlay::cone(
                PatternOverlayKind::Target,
                format!("TGT CONE {:.4}..{:.4}", cone_lo.min(cone_hi), cone_lo.max(cone_hi)),
                last.ts_epoch_secs,
                close,
                cone_t1,
                cone_lo.min(cone_hi),
                cone_lo.max(cone_hi),
            ),
        ];

        return Some(det);
    }

    None
}

fn score_wedge_raw(ctx: &PatternContext, range: f64, break_strength: f32) -> f32 {
    let atr = ctx.atr().max(1e-9);
    let atr_pct = ctx.atr_pct() as f32;

    let break_s = score::clamp01(break_strength / 1.0);
    let range_atr = (range / atr) as f32;

    // Prefer wedges that aren’t microscopic, but not absurdly huge either
    let range_s = if range_atr <= 1.0 {
        0.15
    } else if range_atr < 2.0 {
        0.15 + 0.85 * (range_atr - 1.0)
    } else if range_atr <= 7.0 {
        1.0
    } else {
        0.65
    };

    let vol_pen = score::clamp01((atr_pct / 0.03).max(0.0));

    weighted01(&[
        (0.50, break_s),
        (0.30, range_s),
        (0.20, 1.0 - 0.75 * vol_pen),
    ])
}