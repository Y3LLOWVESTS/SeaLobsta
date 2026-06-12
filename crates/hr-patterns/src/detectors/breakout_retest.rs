use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

// Compatibility alias (in case anything referenced breakout_retest::Detection before)
pub type BreakoutDetection = Detection;

/// Primary detector: breakout/retest (up or down).
/// Designed to be robust and explainable, not overfit.
///
/// Scoring model:
/// - structure: breakout + retest held/rejected
/// - momentum: EMA slope strength (normalized)
/// - volatility penalty: high ATR% reduces confidence slightly
///
/// Output:
/// - raw_score in [0,1] (detector-local)
/// - calibrated to confidence via a conservative curve
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 12 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    // Use a slightly longer level window; exclude last 2 candles so we don’t “cheat”.
    let res = ctx.prior_resistance(36, 2);
    let sup = ctx.prior_support(36, 2);

    let last = ctx.last()?;
    let prev1 = ctx.prev(1)?;
    let prev2 = ctx.prev(2)?;

    // A fairly conservative calibration for breakout/retest:
    // It's "tradeable" only when raw_score is strong.
    let cal = Calibration::new(0.48, 0.93, 1.8);

    // Overlay window: last ~30 candles
    let start_idx = n.saturating_sub(30);
    let t0 = ctx.candles[start_idx].ts_epoch_secs;
    let t1 = last.ts_epoch_secs.max(t0 + 1);

    // --- Up breakout/retest
    if let Some(r) = res {
        let breakout = prev1.close > (r + 0.10 * atr) && prev2.close <= (r + 0.05 * atr);
        // Retest: wick into level but closes holding
        let retest = last.low <= (r + 0.25 * atr) && last.close >= (r - 0.05 * atr);

        if breakout && retest {
            let (raw, mut why_extra) = score_breakout(ctx, /*is_up=*/ true);

            let inv_v = r - 0.60 * atr;
            let tgt_v = r + 2.00 * atr;
            let cone_t1 = last.ts_epoch_secs + (last.timeframe.secs() * 8);
            let cone_lo = last.close + 1.65 * atr;
            let cone_hi = last.close + 2.35 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Structure".to_string(),
                detail: format!("breakout above {:.4} then retest held", r),
                weight: 0.25,
            });
            why.push(WhyPoint {
                short: "Level".to_string(),
                detail: format!(
                    "retest low {:.4} close {:.4} vs level {:.4}",
                    last.low, last.close, r
                ),
                weight: 0.20,
            });
            why.push(WhyPoint {
                short: "Band".to_string(),
                detail: format!(
                    "retest_band=[{:.4}..{:.4}]",
                    r - 0.05 * atr,
                    r + 0.25 * atr
                ),
                weight: 0.08,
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

            let mut det = Detection::from_raw(
                "Breakout Retest",
                Bias::Bullish,
                raw,
                cal,
                Some(format!("Invalidate < {:.4}", inv_v)),
                Some(format!("Target ~ {:.4}", tgt_v)),
                why,
            );

            det.overlays = vec![
                PatternOverlay::hline(PatternOverlayKind::Level, format!("LVL {:.4}", r), r),
                PatternOverlay::zone(
                    PatternOverlayKind::Guide,
                    "RETEST".to_string(),
                    t0,
                    t1,
                    r - 0.05 * atr,
                    r + 0.25 * atr,
                ),
                PatternOverlay::hline(
                    PatternOverlayKind::Invalidation,
                    format!("INV {:.4}", inv_v),
                    inv_v,
                ),
                PatternOverlay::hline(
                    PatternOverlayKind::Target,
                    format!("TGT {:.4}", tgt_v),
                    tgt_v,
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

    // --- Down breakdown/retest
    if let Some(s) = sup {
        let breakdown = prev1.close < (s - 0.10 * atr) && prev2.close >= (s - 0.05 * atr);
        let retest = last.high >= (s - 0.25 * atr) && last.close <= (s + 0.05 * atr);

        if breakdown && retest {
            let (raw, mut why_extra) = score_breakout(ctx, /*is_up=*/ false);

            let inv_v = s + 0.60 * atr;
            let tgt_v = s - 2.00 * atr;
            let cone_t1 = last.ts_epoch_secs + (last.timeframe.secs() * 8);
            let cone_lo = last.close - 2.35 * atr;
            let cone_hi = last.close - 1.65 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Structure".to_string(),
                detail: format!("breakdown below {:.4} then retest rejected", s),
                weight: 0.25,
            });
            why.push(WhyPoint {
                short: "Level".to_string(),
                detail: format!(
                    "retest high {:.4} close {:.4} vs level {:.4}",
                    last.high, last.close, s
                ),
                weight: 0.20,
            });
            why.push(WhyPoint {
                short: "Band".to_string(),
                detail: format!(
                    "retest_band=[{:.4}..{:.4}]",
                    s - 0.25 * atr,
                    s + 0.05 * atr
                ),
                weight: 0.08,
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

            let mut det = Detection::from_raw(
                "Breakdown Retest",
                Bias::Bearish,
                raw,
                cal,
                Some(format!("Invalidate > {:.4}", inv_v)),
                Some(format!("Target ~ {:.4}", tgt_v)),
                why,
            );

            det.overlays = vec![
                PatternOverlay::hline(PatternOverlayKind::Level, format!("LVL {:.4}", s), s),
                PatternOverlay::zone(
                    PatternOverlayKind::Guide,
                    "RETEST".to_string(),
                    t0,
                    t1,
                    s - 0.25 * atr,
                    s + 0.05 * atr,
                ),
                PatternOverlay::hline(
                    PatternOverlayKind::Invalidation,
                    format!("INV {:.4}", inv_v),
                    inv_v,
                ),
                PatternOverlay::hline(
                    PatternOverlayKind::Target,
                    format!("TGT {:.4}", tgt_v),
                    tgt_v,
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

/// Compute detector-local raw score in [0,1] plus standardized WhyPoints.
fn score_breakout(ctx: &PatternContext, is_up: bool) -> (f32, Vec<WhyPoint>) {
    let slope = ctx.fs.ema_slope_norm as f32;
    let slope_abs = slope.abs();
    let atr_pct = ctx.fs.atr_pct as f32;

    // Momentum: strong slope helps.
    let momentum_s = score::clamp01(slope_abs / 0.0012);

    // Direction agreement: slope sign matches breakout direction.
    let dir_ok = if is_up { slope >= 0.0 } else { slope <= 0.0 };
    let dir_s = if dir_ok { 1.0 } else { 0.55 }; // still possible in early reversal

    // Volatility penalty: very volatile → lower score slightly.
    let vol_pen = score::clamp01((atr_pct / 0.03).max(0.0));

    // Structure is binary here (the detect() logic already validated breakout+retest).
    // You can later split this into "strength of breakout" and "quality of retest".
    let structure_s = 1.0_f32;

    // Combine into raw score (0..1)
    // Higher is better; volatility subtracts slightly.
    let raw = weighted01(&[
        (0.50, structure_s),
        (0.25, momentum_s * dir_s),
        (0.25, 1.0 - 0.75 * vol_pen),
    ]);

    let mut why = Vec::new();
    why.push(WhyPoint {
        short: "Momentum".to_string(),
        detail: format!(
            "ema_slope_norm={:.6} momentum_s={:.2} dir_ok={}",
            slope, momentum_s, dir_ok
        ),
        weight: 0.14,
    });
    why.push(WhyPoint {
        short: "Vol".to_string(),
        detail: format!("atr_pct={:.4} vol_pen={:.2}", atr_pct, vol_pen),
        weight: 0.10,
    });

    (raw, why)
}