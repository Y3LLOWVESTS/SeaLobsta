// crates/hr-patterns/src/detectors/sweep_reclaim.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, WhyPoint};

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

            // Mild preference: not already ripping upward (sweep patterns often appear after down/flat)
            let slope = ctx.fs.ema_slope_norm as f32;
            let slope_pen = score::clamp01((slope / 0.0015).max(0.0)); // penalize strong up

            let raw = weighted01(&[
                (0.45, wick_s),
                (0.45, reclaim_s),
                (0.10, 1.0 - 0.60 * slope_pen),
            ]);

            let inv = sup - 0.60 * atr;
            let tgt = close + 1.50 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Sweep".to_string(),
                detail: format!(
                    "Bull sweep: low {:.4} < sup {:.4} (pad {:.4}); close {:.4} > sup+pad",
                    last.low, sup, sweep_pad, close
                ),
                weight: 0.18,
            });
            why.push(WhyPoint {
                short: "Strength".to_string(),
                detail: format!(
                    "wick_depth_atr={:.2} reclaim_atr={:.2} slope={:.6}",
                    wick_depth_atr, reclaim_atr, slope
                ),
                weight: 0.12,
            });

            return Some(Detection::from_raw(
                "Sweep Reclaim",
                Bias::Bullish,
                raw,
                cal,
                Some(format!("Invalidate < {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            ));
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

            // Mild preference: not already dumping hard (often after up/flat)
            let slope = ctx.fs.ema_slope_norm as f32;
            let slope_pen = score::clamp01(((-slope) / 0.0015).max(0.0)); // penalize strong down

            let raw = weighted01(&[
                (0.45, wick_s),
                (0.45, reject_s),
                (0.10, 1.0 - 0.60 * slope_pen),
            ]);

            let inv = res + 0.60 * atr;
            let tgt = close - 1.50 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Sweep".to_string(),
                detail: format!(
                    "Bear sweep: high {:.4} > res {:.4} (pad {:.4}); close {:.4} < res-pad",
                    last.high, res, sweep_pad, close
                ),
                weight: 0.18,
            });
            why.push(WhyPoint {
                short: "Strength".to_string(),
                detail: format!(
                    "wick_depth_atr={:.2} reject_atr={:.2} slope={:.6}",
                    wick_depth_atr, reject_atr, slope
                ),
                weight: 0.12,
            });

            return Some(Detection::from_raw(
                "Sweep Reject",
                Bias::Bearish,
                raw,
                cal,
                Some(format!("Invalidate > {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            ));
        }
    }

    None
}