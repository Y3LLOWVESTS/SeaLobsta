// crates/hr-patterns/src/detectors/inside_bar.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 6 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    // Pattern uses last 3 candles: mother bar, inside bar, breakout/breakdown
    let mom = ctx.prev(2)?;
    let ib = ctx.prev(1)?;
    let last = ctx.prev(0)?;
    let close = last.close;

    let cal = Calibration::new(0.44, 0.90, 1.85);

    // Inside-bar definition with a little ATR pad (avoid micro-equality false hits)
    let pad = 0.06 * atr;
    let ib_inside =
        ib.low > mom.low + pad && ib.high < mom.high - pad && (mom.high - mom.low) > 0.35 * atr;

    if !ib_inside {
        return None;
    }

    // Breakout thresholds
    let up_break = close >= mom.high + 0.12 * atr;
    let dn_break = close <= mom.low - 0.12 * atr;

    if !up_break && !dn_break {
        return None;
    }

    // Direction sanity: don't take an "up" breakout in a hard down slope, etc.
    let slope = ctx.slope();
    let dir_ok = if up_break { slope >= -0.002 } else { slope <= 0.002 };

    // Score components
    let mom_range = (mom.high - mom.low).abs().max(1e-9);
    let range_atr = (mom_range / atr) as f32;

    // Prefer mother bars that aren't absurdly huge (too noisy), but not tiny either.
    let range_pen = score::clamp01(1.0 - (range_atr / 6.0));
    let dir_s = if dir_ok { 1.0 } else { 0.65 };

    let break_strength = if up_break {
        ((close - mom.high) / atr) as f32
    } else {
        ((mom.low - close) / atr) as f32
    };
    let break_s = score::clamp01(break_strength / 1.4);

    let raw = weighted01(&[(0.50, break_s * dir_s), (0.30, 1.0), (0.20, range_pen)]);

    let (name, bias) = if up_break {
        ("Inside Bar Breakout", Bias::Bullish)
    } else {
        ("Inside Bar Breakdown", Bias::Bearish)
    };

    let (inv, tgt, inv_s, tgt_s) = if up_break {
        let inv = mom.low - 0.60 * atr;
        let tgt = close + 1.75 * atr;
        (
            inv,
            tgt,
            format!("Invalidate < {:.4}", inv),
            format!("Target ~ {:.4}", tgt),
        )
    } else {
        let inv = mom.high + 0.60 * atr;
        let tgt = close - 1.75 * atr;
        (
            inv,
            tgt,
            format!("Invalidate > {:.4}", inv),
            format!("Target ~ {:.4}", tgt),
        )
    };

    let mut why = Vec::new();
    why.push(WhyPoint {
        short: "Inside".to_string(),
        detail: format!(
            "IB inside MOM (pad {:.3}): mom[{:.4},{:.4}] ib[{:.4},{:.4}]",
            pad, mom.low, mom.high, ib.low, ib.high
        ),
        weight: 0.18,
    });
    why.push(WhyPoint {
        short: "Break".to_string(),
        detail: format!(
            "break_s={:.2} dir_ok={} slope={:.6} range_atr={:.2}",
            break_s, dir_ok, slope, range_atr
        ),
        weight: 0.14,
    });

    let mut det = Detection::from_raw(name, bias, raw, cal, Some(inv_s), Some(tgt_s), why);

    // Structured overlays (contract-first)
    let t0 = mom.ts_epoch_secs;
    let t1 = last.ts_epoch_secs + last.timeframe.secs();
    let zlo = mom.low.min(mom.high);
    let zhi = mom.low.max(mom.high);

    det.overlays = vec![
        PatternOverlay::zone(PatternOverlayKind::Guide, "MOTHER".to_string(), t0, t1, zlo, zhi),
        PatternOverlay::hline(
            PatternOverlayKind::Level,
            format!("MOM_H {:.4}", mom.high),
            mom.high,
        ),
        PatternOverlay::hline(
            PatternOverlayKind::Level,
            format!("MOM_L {:.4}", mom.low),
            mom.low,
        ),
        PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
        PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
    ];

    Some(det)
}