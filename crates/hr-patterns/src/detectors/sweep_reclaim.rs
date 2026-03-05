// crates/hr-patterns/src/detectors/sweep_reclaim.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

/// Liquidity sweep + reclaim (a.k.a. stop-hunt / spring / upthrust).
///
/// Bullish:
/// - price wicks below prior support, but CLOSES back above it (reclaim)
///
/// Bearish:
/// - price wicks above prior resistance, but CLOSES back below it (reject)
///
/// Conservative: requires sweep AND reclaim/reject on the last candle.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 24 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    let last = ctx.last()?;
    let close = last.close;
    let cal = Calibration::new(0.46, 0.92, 1.9);

    // Use a decent prior window; exclude the last 2 candles so we don’t “support=last wick”
    let sup = ctx.prior_support(48, 2)?;
    let res = ctx.prior_resistance(48, 2)?;

    // Thresholds (ATR-based)
    let sweep_pad = 0.10 * atr;
    let reclaim_pad = 0.05 * atr;

    let t0 = last.ts_epoch_secs;
    let t1 = last.ts_epoch_secs + last.timeframe.secs();

    // --- Bullish sweep/reclaim ---
    {
        let swept = last.low <= sup - sweep_pad;
        let reclaimed = close >= sup + reclaim_pad;

        if swept && reclaimed {
            let wick_depth_atr = ((sup - last.low) / atr).max(0.0) as f32;
            let reclaim_atr = ((close - sup) / atr).max(0.0) as f32;

            // Prefer a meaningful sweep wick and a real reclaim close.
            let wick_s = score::clamp01(wick_depth_atr / 1.25);
            let reclaim_s = score::clamp01(reclaim_atr / 0.75);

            let raw = weighted01(&[(0.55, wick_s), (0.45, reclaim_s)]);

            let inv = sup - 0.75 * atr;
            let tgt = close + 2.0 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Sweep".to_string(),
                detail: format!(
                    "Bull: swept below sup={:.4} by {:.2} ATR; reclaim {:.2} ATR",
                    sup, wick_depth_atr, reclaim_atr
                ),
                weight: 0.18,
            });
            why.push(WhyPoint {
                short: "Levels".to_string(),
                detail: format!("sup={:.4} res={:.4}", sup, res),
                weight: 0.10,
            });

            let mut det = Detection::from_raw(
                "Sweep Reclaim",
                Bias::Bullish,
                raw,
                cal,
                Some(format!("Invalidate < {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            );

            let zlo = last.low.min(sup);
            let zhi = last.low.max(sup);

            det.overlays = vec![
                PatternOverlay::zone(PatternOverlayKind::Guide, "SWEEP".to_string(), t0, t1, zlo, zhi),
                PatternOverlay::hline(PatternOverlayKind::Level, format!("SUP {:.4}", sup), sup),
                PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
            ];

            return Some(det);
        }
    }

    // --- Bearish sweep/reject ---
    {
        let swept = last.high >= res + sweep_pad;
        let rejected = close <= res - reclaim_pad;

        if swept && rejected {
            let wick_depth_atr = ((last.high - res) / atr).max(0.0) as f32;
            let reject_atr = ((res - close) / atr).max(0.0) as f32;

            let wick_s = score::clamp01(wick_depth_atr / 1.25);
            let reject_s = score::clamp01(reject_atr / 0.75);

            let raw = weighted01(&[(0.55, wick_s), (0.45, reject_s)]);

            let inv = res + 0.75 * atr;
            let tgt = close - 2.0 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Sweep".to_string(),
                detail: format!(
                    "Bear: swept above res={:.4} by {:.2} ATR; reject {:.2} ATR",
                    res, wick_depth_atr, reject_atr
                ),
                weight: 0.18,
            });
            why.push(WhyPoint {
                short: "Levels".to_string(),
                detail: format!("sup={:.4} res={:.4}", sup, res),
                weight: 0.10,
            });

            let mut det = Detection::from_raw(
                "Sweep Reject",
                Bias::Bearish,
                raw,
                cal,
                Some(format!("Invalidate > {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            );

            let zlo = res.min(last.high);
            let zhi = res.max(last.high);

            det.overlays = vec![
                PatternOverlay::zone(PatternOverlayKind::Guide, "SWEEP".to_string(), t0, t1, zlo, zhi),
                PatternOverlay::hline(PatternOverlayKind::Level, format!("RES {:.4}", res), res),
                PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
            ];

            return Some(det);
        }
    }

    None
}