// crates/hr-patterns/src/detectors/bb_squeeze.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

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

    let (name, bias, inv_p, tgt_p, sig_p) = if up_break {
        (
            "BB Squeeze Breakout",
            Bias::Bullish,
            bb_mid - 0.75 * atr,
            close + 2.00 * atr,
            bb_up,
        )
    } else {
        (
            "BB Squeeze Breakdown",
            Bias::Bearish,
            bb_mid + 0.75 * atr,
            close - 2.00 * atr,
            bb_lo,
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

    let mut det = Detection::from_raw(
        name,
        bias,
        raw,
        cal,
        Some(format!(
            "Invalidate {} {:.4}",
            if up_break { "<" } else { ">" },
            inv_p
        )),
        Some(format!("Target ~ {:.4}", tgt_p)),
        why,
    );

    // Overlays:
    // - BB lines as GUIDE
    // - a squeeze window zone over recent bars (tight bands band)
    // - SIG line at the band boundary we broke
    // - INV/TGT lines
    let win = 30usize.min(n);
    let t0 = ctx.candles[n - win].ts_epoch_secs;
    let t1 = last.ts_epoch_secs + last.timeframe.secs();
    let zlo = bb_lo.min(bb_up);
    let zhi = bb_lo.max(bb_up);

    det.overlays = vec![
        PatternOverlay::hline(PatternOverlayKind::Guide, format!("BB_UP {:.4}", bb_up), bb_up),
        PatternOverlay::hline(PatternOverlayKind::Guide, format!("BB_MID {:.4}", bb_mid), bb_mid),
        PatternOverlay::hline(PatternOverlayKind::Guide, format!("BB_LO {:.4}", bb_lo), bb_lo),
        PatternOverlay::zone(PatternOverlayKind::Guide, "SQUEEZE".to_string(), t0, t1, zlo, zhi),
        PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig_p), sig_p),
        PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv_p), inv_p),
        PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt_p), tgt_p),
    ];

    Some(det)
}