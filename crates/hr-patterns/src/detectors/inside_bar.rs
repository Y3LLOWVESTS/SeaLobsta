// crates/hr-patterns/src/detectors/inside_bar.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, WhyPoint};

use super::Detection;

/// Inside Bar breakout detector:
/// - prev1 candle is an "inside bar" inside prev2 range
/// - last candle breaks above/below the "mother bar" (prev2) boundary
///
/// Conservative: requires the breakout candle (last) to CLOSE beyond boundary by ATR pad.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 6 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    let last = ctx.prev(0)?;
    let ib = ctx.prev(1)?;     // inside bar
    let mom = ctx.prev(2)?;    // mother bar

    // Classic inside bar condition (w/ tiny tolerance)
    let tol = 0.02 * atr;
    let inside = (ib.high <= mom.high + tol) && (ib.low >= mom.low - tol);
    if !inside {
        return None;
    }

    // Require breakout close
    let pad = 0.12 * atr;
    let up_break = last.close >= mom.high + pad;
    let dn_break = last.close <= mom.low - pad;

    if !(up_break || dn_break) {
        return None;
    }

    let cal = Calibration::new(0.44, 0.90, 1.8);

    let mom_range_atr = ((mom.high - mom.low).abs() / atr).max(1e-9) as f32;
    let tight_s = score::clamp01(1.0 / (1.0 + 0.75 * mom_range_atr)); // tighter mother bar is better

    let break_strength = if up_break {
        ((last.close - mom.high) / atr) as f32
    } else {
        ((mom.low - last.close) / atr) as f32
    };
    let break_s = score::clamp01(break_strength / 1.0);

    let raw = weighted01(&[(0.45, tight_s), (0.55, break_s)]);

    let (name, bias, inv, tgt) = if up_break {
        (
            "Inside Bar Breakout",
            Bias::Bullish,
            mom.low - 0.60 * atr,
            last.close + 1.50 * atr,
        )
    } else {
        (
            "Inside Bar Breakdown",
            Bias::Bearish,
            mom.high + 0.60 * atr,
            last.close - 1.50 * atr,
        )
    };

    let mut why = Vec::new();
    why.push(WhyPoint {
        short: "Inside".to_string(),
        detail: format!(
            "inside bar: ib[H {:.4} L {:.4}] within mom[H {:.4} L {:.4}] tol={:.4}",
            ib.high, ib.low, mom.high, mom.low, tol
        ),
        weight: 0.16,
    });
    why.push(WhyPoint {
        short: "Break".to_string(),
        detail: format!(
            "break_strength_atr={:.2} mom_range_atr={:.2}",
            break_strength, mom_range_atr
        ),
        weight: 0.12,
    });

    Some(Detection::from_raw(
        name,
        bias,
        raw,
        cal,
        Some(format!("Invalidate {}", if up_break {
            format!("< {:.4}", inv)
        } else {
            format!("> {:.4}", inv)
        })),
        Some(format!("Target ~ {:.4}", tgt)),
        why,
    ))
}