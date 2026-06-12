use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

/// Detector: Range Rejection (at prior support/resistance).
///
/// Intent: very operator-friendly, conservative mean-reversion signal:
/// - "We poked above resistance and got rejected back below" (bearish)
/// - "We poked below support and got rejected back above" (bullish)
///
/// Uses only:
/// - prior_resistance/prior_support
/// - ATR for tolerances
/// - last/prev candles
///
/// This is deliberately simple and explainable.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 16 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    // Define the "range" from prior highs/lows (exclude the last 2 candles to avoid cheating).
    let res = ctx.prior_resistance(48, 2)?;
    let sup = ctx.prior_support(48, 2)?;

    // If the range is too narrow relative to ATR, skip (not meaningful).
    let range = res - sup;
    if range <= 0.35 * atr {
        return None;
    }

    let last = ctx.last()?;
    let prev = ctx.prev(1)?;

    // Buffers (ATR-scaled) for "pierce" and "back inside".
    // pierce: wick beyond the level
    // reclaim: close back inside the range
    let pierce = 0.15 * atr;
    let reclaim = 0.05 * atr;

    // Overlay time window: last ~60 bars (or all we have)
    let start_idx = n.saturating_sub(60);
    let t0 = ctx.candles[start_idx].ts_epoch_secs;
    let t1 = last.ts_epoch_secs.max(t0 + 1);

    // --- Bearish: rejected at resistance (liquidity grab above res then close back inside)
    {
        let pierced = last.high >= res + pierce;
        let back_inside = last.close <= res - reclaim;

        // Extra confirmation: previous close was near/under resistance (approach).
        let approached = prev.close >= res - 0.30 * atr;

        if pierced && back_inside && approached {
            let (raw, mut why_extra) =
                score_rejection(ctx, /*is_bearish=*/ true, range, res, sup, atr);

            let inv = res + 0.60 * atr;
            let tgt = (res + sup) * 0.5; // mean of range
            let cone_t1 = last.ts_epoch_secs + (last.timeframe.secs() * 8);
            let cone_lo = last.close - 2.35 * atr;
            let cone_hi = last.close - 1.65 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Range".to_string(),
                detail: format!(
                    "range sup={:.4} res={:.4} (width {:.2} ATR)",
                    sup,
                    res,
                    range / atr
                ),
                weight: 0.18,
            });
            why.push(WhyPoint {
                short: "Pierce".to_string(),
                detail: format!(
                    "high {:.4} pierced res {:.4} by {:.2} ATR",
                    last.high,
                    res,
                    (last.high - res) / atr
                ),
                weight: 0.20,
            });
            why.push(WhyPoint {
                short: "Reclaim".to_string(),
                detail: format!(
                    "close {:.4} back inside (<= res {:.4} - {:.2} ATR)",
                    last.close,
                    res,
                    reclaim / atr
                ),
                weight: 0.20,
            });
            why.push(WhyPoint {
                short: "Cone".to_string(),
                detail: format!(
                    "target cone {:.4}..{:.4}",
                    cone_lo.min(cone_hi),
                    cone_lo.max(cone_hi)
                ),
                weight: 0.08,
            });
            why.append(&mut why_extra);

            // Calibration: range rejection is useful but can be noisy → conservative.
            let cal = Calibration::new(0.43, 0.90, 1.7);

            let mut det = Detection::from_raw(
                "Range Rejection High",
                Bias::Bearish,
                raw,
                cal,
                Some(format!("Invalidate > {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            );

            // Structured overlays
            det.overlays = vec![
                PatternOverlay::hline(PatternOverlayKind::Level, format!("RES {:.4}", res), res),
                PatternOverlay::hline(PatternOverlayKind::Level, format!("SUP {:.4}", sup), sup),
                PatternOverlay::zone(
                    PatternOverlayKind::Guide,
                    "REJECT ZONE".to_string(),
                    t0,
                    t1,
                    res - reclaim,
                    res + pierce,
                ),
                PatternOverlay::hline(
                    PatternOverlayKind::Invalidation,
                    format!("INV {:.4}", inv),
                    inv,
                ),
                PatternOverlay::hline(
                    PatternOverlayKind::Target,
                    format!("TGT {:.4}", tgt),
                    tgt,
                ),
                PatternOverlay::cone(
                    PatternOverlayKind::Target,
                    format!(
                        "TGT CONE {:.4}..{:.4}",
                        cone_lo.min(cone_hi),
                        cone_lo.max(cone_hi)
                    ),
                    last.ts_epoch_secs,
                    last.close,
                    cone_t1,
                    cone_lo.min(cone_hi),
                    cone_lo.max(cone_hi),
                ),
            ];

            return Some(det);
        }
    }

    // --- Bullish: rejected at support (liquidity grab below sup then close back inside)
    {
        let pierced = last.low <= sup - pierce;
        let back_inside = last.close >= sup + reclaim;
        let approached = prev.close <= sup + 0.30 * atr;

        if pierced && back_inside && approached {
            let (raw, mut why_extra) =
                score_rejection(ctx, /*is_bearish=*/ false, range, res, sup, atr);

            let inv = sup - 0.60 * atr;
            let tgt = (res + sup) * 0.5;
            let cone_t1 = last.ts_epoch_secs + (last.timeframe.secs() * 8);
            let cone_lo = last.close + 1.65 * atr;
            let cone_hi = last.close + 2.35 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Range".to_string(),
                detail: format!(
                    "range sup={:.4} res={:.4} (width {:.2} ATR)",
                    sup,
                    res,
                    range / atr
                ),
                weight: 0.18,
            });
            why.push(WhyPoint {
                short: "Pierce".to_string(),
                detail: format!(
                    "low {:.4} pierced sup {:.4} by {:.2} ATR",
                    last.low,
                    sup,
                    (sup - last.low) / atr
                ),
                weight: 0.20,
            });
            why.push(WhyPoint {
                short: "Reclaim".to_string(),
                detail: format!(
                    "close {:.4} back inside (>= sup {:.4} + {:.2} ATR)",
                    last.close,
                    sup,
                    reclaim / atr
                ),
                weight: 0.20,
            });
            why.push(WhyPoint {
                short: "Cone".to_string(),
                detail: format!(
                    "target cone {:.4}..{:.4}",
                    cone_lo.min(cone_hi),
                    cone_lo.max(cone_hi)
                ),
                weight: 0.08,
            });
            why.append(&mut why_extra);

            let cal = Calibration::new(0.43, 0.90, 1.7);

            let mut det = Detection::from_raw(
                "Range Rejection Low",
                Bias::Bullish,
                raw,
                cal,
                Some(format!("Invalidate < {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            );

            det.overlays = vec![
                PatternOverlay::hline(PatternOverlayKind::Level, format!("RES {:.4}", res), res),
                PatternOverlay::hline(PatternOverlayKind::Level, format!("SUP {:.4}", sup), sup),
                PatternOverlay::zone(
                    PatternOverlayKind::Guide,
                    "REJECT ZONE".to_string(),
                    t0,
                    t1,
                    sup - pierce,
                    sup + reclaim,
                ),
                PatternOverlay::hline(
                    PatternOverlayKind::Invalidation,
                    format!("INV {:.4}", inv),
                    inv,
                ),
                PatternOverlay::hline(
                    PatternOverlayKind::Target,
                    format!("TGT {:.4}", tgt),
                    tgt,
                ),
                PatternOverlay::cone(
                    PatternOverlayKind::Target,
                    format!(
                        "TGT CONE {:.4}..{:.4}",
                        cone_lo.min(cone_hi),
                        cone_lo.max(cone_hi)
                    ),
                    last.ts_epoch_secs,
                    last.close,
                    cone_t1,
                    cone_lo.min(cone_hi),
                    cone_lo.max(cone_hi),
                ),
            ];

            return Some(det);
        }
    }

    None
}

fn score_rejection(
    ctx: &PatternContext,
    is_bearish: bool,
    range: f64,
    res: f64,
    sup: f64,
    atr: f64,
) -> (f32, Vec<WhyPoint>) {
    let slope = ctx.fs.ema_slope_norm as f32;
    let slope_abs = slope.abs();
    let atr_pct = ctx.fs.atr_pct as f32;

    // Prefer ranging: lower slope is better.
    let range_s = score::clamp01(1.0 - (slope_abs / 0.0012));

    // Range width: too small is bad; too huge is also less "mean reversion".
    // Sweet spot around ~1.5–4 ATR.
    let width_atr = (range / atr) as f32;
    let width_s = if width_atr <= 1.0 {
        0.0
    } else if width_atr < 1.5 {
        (width_atr - 1.0) / 0.5
    } else if width_atr <= 4.0 {
        1.0
    } else if width_atr < 7.0 {
        1.0 - (width_atr - 4.0) / 3.0
    } else {
        0.2
    }
    .clamp(0.0, 1.0);

    // Direction agreement: for rejection we actually prefer slope not fighting us too hard.
    // If slope strongly favors the opposite direction, reduce score.
    let dir_ok = if is_bearish { slope <= 0.0 } else { slope >= 0.0 };
    let dir_s = if dir_ok { 1.0 } else { 0.65 };

    // Volatility penalty: high ATR% makes fakeouts more common.
    let vol_pen = score::clamp01((atr_pct / 0.03).max(0.0));

    // Simple structural term: always 1.0 if detect() fired.
    let structure_s = 1.0_f32;

    let raw = weighted01(&[
        (0.45, structure_s),
        (0.25, range_s * dir_s),
        (0.20, width_s),
        (0.10, 1.0 - 0.80 * vol_pen),
    ]);

    let mut why = Vec::new();
    why.push(WhyPoint {
        short: "Fit".to_string(),
        detail: format!(
            "range_s={:.2} dir_ok={} width_atr={:.2} width_s={:.2}",
            range_s, dir_ok, width_atr, width_s
        ),
        weight: 0.14,
    });
    why.push(WhyPoint {
        short: "Vol".to_string(),
        detail: format!("atr_pct={:.4} vol_pen={:.2}", atr_pct, vol_pen),
        weight: 0.10,
    });
    why.push(WhyPoint {
        short: "Levels".to_string(),
        detail: format!("sup={:.4} res={:.4}", sup, res),
        weight: 0.06,
    });

    (raw, why)
}