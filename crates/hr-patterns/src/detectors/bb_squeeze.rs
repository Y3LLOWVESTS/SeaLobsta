// crates/hr-patterns/src/detectors/bb_squeeze.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, WhyPoint};

use super::Detection;

/// Bollinger Band squeeze breakout.
///
/// Heuristic:
/// - bandwidth z-score is low (tight squeeze)
/// - last close breaks above upper band (bull) or below lower band (bear)
///
/// Conservative: requires CLOSE outside band.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 30 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    let bb_mid = ctx.fs.bb_mid;
    let bb_up = ctx.fs.bb_upper;
    let bb_lo = ctx.fs.bb_lower;

    // If BB not computed yet / invalid, bail
    if bb_mid.abs() < 1e-12 || bb_up <= bb_lo {
        return None;
    }

    let last = ctx.last()?;
    let close = last.close;

    let bw_z = ctx.fs.bb_bw_z;
    // Squeeze-ish: negative z means bandwidth below its recent mean
    let squeeze_s = score::clamp01(((-bw_z) as f32) / 1.25);

    // Require actual band break on close
    let pad = 0.10 * atr;
    let up_break = close >= bb_up + pad;
    let dn_break = close <= bb_lo - pad;
    if !(up_break || dn_break) {
        return None;
    }

    let break_strength = if up_break {
        ((close - bb_up) / atr) as f32
    } else {
        ((bb_lo - close) / atr) as f32
    };
    let break_s = score::clamp01(break_strength / 1.0);

    // Mild preference for agreement with EMA slope direction
    let slope = ctx.fs.ema_slope_norm as f32;
    let dir_ok = if up_break { slope >= 0.0 } else { slope <= 0.0 };
    let dir_s = if dir_ok { 1.0 } else { 0.70 };

    let cal = Calibration::new(0.46, 0.93, 2.0);
    let raw = weighted01(&[
        (0.50, squeeze_s),
        (0.45, break_s * dir_s),
        (0.05, 1.0),
    ]);

    let (name, bias, inv, tgt) = if up_break {
        (
            "BB Squeeze Breakout",
            Bias::Bullish,
            bb_mid - 0.75 * atr,
            close + 2.00 * atr,
        )
    } else {
        (
            "BB Squeeze Breakdown",
            Bias::Bearish,
            bb_mid + 0.75 * atr,
            close - 2.00 * atr,
        )
    };

    let mut why = Vec::new();
    why.push(WhyPoint {
        short: "Squeeze".to_string(),
        detail: format!("bb_bw_z={:.3} squeeze_s={:.2}", bw_z, squeeze_s),
        weight: 0.14,
    });
    why.push(WhyPoint {
        short: "Break".to_string(),
        detail: format!(
            "break_strength_atr={:.2} break_s={:.2} dir_ok={} ema_slope_norm={:.6}",
            break_strength, break_s, dir_ok, slope
        ),
        weight: 0.14,
    });
    why.push(WhyPoint {
        short: "Bands".to_string(),
        detail: format!("bb_lo={:.4} bb_mid={:.4} bb_up={:.4}", bb_lo, bb_mid, bb_up),
        weight: 0.08,
    });

    Some(Detection::from_raw(
        name,
        bias,
        raw,
        cal,
        Some(format!(
            "Invalidate {} {:.4}",
            if up_break { "<" } else { ">" },
            inv
        )),
        Some(format!("Target ~ {:.4}", tgt)),
        why,
    ))
}