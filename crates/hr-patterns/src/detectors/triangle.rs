// crates/hr-patterns/src/detectors/triangle.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, WhyPoint};

use super::Detection;

/// Triangle breakout detector (Ascending / Descending / Symmetric).
/// Conservative: requires a breakout on last close.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 80 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    let lookback = 160usize.min(n);
    let lr = 2usize;

    let highs = ctx.pivot_highs(lookback, lr);
    let lows = ctx.pivot_lows(lookback, lr);

    if highs.len() < 3 || lows.len() < 3 {
        return None;
    }

    let last = ctx.last()?;
    let close = last.close;

    let tol = (0.45 * atr).max(0.0020 * ctx.close());
    let cal = Calibration::new(0.45, 0.91, 1.8);

    // Grab last 3 pivot highs/lows
    let h3 = &highs[highs.len().saturating_sub(3)..];
    let l3 = &lows[lows.len().saturating_sub(3)..];

    let (h0i, h0) = h3[0];
    let (h1i, h1) = h3[1];
    let (h2i, h2) = h3[2];

    let (l0i, l0) = l3[0];
    let (l1i, l1) = l3[1];
    let (l2i, l2) = l3[2];

    // Ensure some time ordering sanity (not strictly required but helps stability)
    if !(h0i < h1i && h1i < h2i && l0i < l1i && l1i < l2i) {
        // pivots can interleave; still okay. don’t hard fail.
    }

    // Ascending: highs flat-ish, lows rising
    let highs_flat = (h0 - h2).abs() <= tol && (h1 - h2).abs() <= tol;
    let lows_rising = l2 > l1 + 0.10 * atr && l1 > l0 + 0.10 * atr;

    // Descending: lows flat-ish, highs falling
    let lows_flat = (l0 - l2).abs() <= tol && (l1 - l2).abs() <= tol;
    let highs_falling = h2 < h1 - 0.10 * atr && h1 < h0 - 0.10 * atr;

    // Symmetric: highs falling and lows rising (range narrowing)
    let sym = highs_falling && lows_rising;
    let range_old = (h0 - l0).max(1e-12);
    let range_new = (h2 - l2).max(1e-12);
    let narrowing = range_new <= 0.82 * range_old;

    // Determine “bounds”
    let res = h2.max(h1).max(h0);
    let sup = l2.min(l1).min(l0);

    // Require breakout
    let up_break = close >= res + 0.12 * atr;
    let dn_break = close <= sup - 0.12 * atr;

    // Choose best pattern type
    if highs_flat && lows_rising && up_break {
        let raw = score_triangle_raw(ctx, /*quality=*/ 1.0, /*break_strength=*/ ((close - res) / atr) as f32);
        let mut why = Vec::new();
        why.push(WhyPoint {
            short: "AscTri".to_string(),
            detail: format!("highs flat (tol={:.4}), lows rising; breakout above res={:.4}", tol, res),
            weight: 0.16,
        });

        return Some(Detection::from_raw(
            "Ascending Triangle",
            Bias::Bullish,
            raw,
            cal,
            Some(format!("Invalidate < {:.4}", (res - 0.70 * atr))),
            Some(format!("Target ~ {:.4}", (close + 2.0 * atr))),
            why,
        ));
    }

    if lows_flat && highs_falling && dn_break {
        let raw = score_triangle_raw(ctx, /*quality=*/ 1.0, /*break_strength=*/ ((sup - close) / atr) as f32);
        let mut why = Vec::new();
        why.push(WhyPoint {
            short: "DescTri".to_string(),
            detail: format!("lows flat (tol={:.4}), highs falling; breakdown below sup={:.4}", tol, sup),
            weight: 0.16,
        });

        return Some(Detection::from_raw(
            "Descending Triangle",
            Bias::Bearish,
            raw,
            cal,
            Some(format!("Invalidate > {:.4}", (sup + 0.70 * atr))),
            Some(format!("Target ~ {:.4}", (close - 2.0 * atr))),
            why,
        ));
    }

    if sym && narrowing && (up_break || dn_break) {
        let bias = if up_break { Bias::Bullish } else { Bias::Bearish };
        let break_strength = if up_break {
            ((close - res) / atr) as f32
        } else {
            ((sup - close) / atr) as f32
        };

        let raw = score_triangle_raw(ctx, /*quality=*/ 0.92, break_strength);
        let mut why = Vec::new();
        why.push(WhyPoint {
            short: "SymTri".to_string(),
            detail: format!(
                "sym triangle: narrowing {:.2} (old {:.4} new {:.4}), break_strength={:.2}",
                (range_new / range_old),
                range_old,
                range_new,
                break_strength
            ),
            weight: 0.16,
        });

        let (inv, tgt) = if up_break {
            (format!("Invalidate < {:.4}", (res - 0.70 * atr)), format!("Target ~ {:.4}", (close + 2.0 * atr)))
        } else {
            (format!("Invalidate > {:.4}", (sup + 0.70 * atr)), format!("Target ~ {:.4}", (close - 2.0 * atr)))
        };

        return Some(Detection::from_raw("Sym Triangle", bias, raw, cal, Some(inv), Some(tgt), why));
    }

    None
}

fn score_triangle_raw(ctx: &PatternContext, quality: f32, break_strength: f32) -> f32 {
    let atr_pct = ctx.atr_pct() as f32;
    let slope = ctx.slope().abs() as f32;

    // Break term saturates around ~1 ATR beyond boundary
    let break_s = score::clamp01(break_strength / 1.0);

    // Trend agreement: triangles in strong trend can be continuation; don’t punish too much.
    let trend_s = score::clamp01(slope / 0.0012);

    // Volatility penalty: super high ATR% = noisier breaks
    let vol_pen = score::clamp01((atr_pct / 0.03).max(0.0));

    weighted01(&[
        (0.45, break_s),
        (0.25, quality),
        (0.20, 0.55 + 0.45 * trend_s),
        (0.10, 1.0 - 0.75 * vol_pen),
    ])
}