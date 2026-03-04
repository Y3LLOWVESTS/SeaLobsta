// crates/hr-patterns/src/detectors/ema_pullback.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

/// EMA pullback continuation:
///
/// Bullish:
/// - trend up (ema_slope_norm positive and meaningful)
/// - pullback toward EMA (fast/slow zone)
/// - last candle shows bounce (bull close and closes back above EMA zone)
///
/// Bearish mirrors it.
///
/// Conservative: requires a “touch” into EMA zone and a close back out.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 30 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    let last = ctx.last()?;
    let close = last.close;

    let ema_f = ctx.fs.ema_fast;
    let ema_s = ctx.fs.ema_slow;

    // if EMAs missing, bail
    if ema_f.abs() < 1e-12 || ema_s.abs() < 1e-12 {
        return None;
    }

    let zone_lo = ema_f.min(ema_s);
    let zone_hi = ema_f.max(ema_s);
    let zone_mid = (zone_lo + zone_hi) * 0.5;

    let slope = ctx.fs.ema_slope_norm as f32;
    let slope_abs = slope.abs();

    let cal = Calibration::new(0.46, 0.92, 1.85);

    // How strong is the trend?
    let trend_s = score::clamp01(slope_abs / 0.0014);

    // How close did we get to the EMA zone?
    let touch_pad = 0.20 * atr;
    let touched_zone = (last.low <= zone_hi + touch_pad) && (last.high >= zone_lo - touch_pad);

    if !touched_zone {
        return None;
    }

    // Bounce / reject conditions
    let is_bull = last.close >= last.open;
    let is_bear = last.close < last.open;

    // RSI sanity (not a hard gate, but helps)
    let rsi = ctx.fs.rsi_14;

    // Overlay time window: last ~60 bars (or all we have)
    let start_idx = n.saturating_sub(60);
    let t0 = ctx.candles[start_idx].ts_epoch_secs;
    let t1 = last.ts_epoch_secs.max(t0 + 1);

    // Base overlays common to both bull/bear: EMA zone + EMA midline segment
    let mut base_overlays: Vec<PatternOverlay> = Vec::new();
    base_overlays.push(PatternOverlay::Zone {
        kind: PatternOverlayKind::Guide,
        label: format!("EMA ZONE [{:.4}..{:.4}]", zone_lo, zone_hi),
        t0,
        t1,
        lo: zone_lo,
        hi: zone_hi,
    });
    base_overlays.push(PatternOverlay::Segment {
        kind: PatternOverlayKind::Guide,
        label: "EMA MID".to_string(),
        t0,
        p0: zone_mid,
        t1,
        p1: zone_mid,
    });

    // --- Bullish pullback ---
    {
        let trend_up = slope > 0.00025;
        let bounced = close >= zone_hi + 0.05 * atr; // reclaimed above zone

        if trend_up && is_bull && bounced && rsi >= 35.0 && rsi <= 75.0 {
            let prox = ((zone_hi - last.low).max(0.0) / atr) as f32;
            let prox_s = score::clamp01(prox / 1.5); // deeper touch is better, up to ~1.5 ATR

            let raw = weighted01(&[
                (0.45, trend_s),
                (0.35, prox_s),
                (0.20, score::clamp01(((close - zone_hi) / atr) as f32)),
            ]);

            let inv = zone_lo - 0.75 * atr;
            let tgt = close + 2.00 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Trend".to_string(),
                detail: format!("ema_slope_norm={:.6} trend_s={:.2}", slope, trend_s),
                weight: 0.12,
            });
            why.push(WhyPoint {
                short: "Pullback".to_string(),
                detail: format!(
                    "touched EMA zone [{:.4}..{:.4}], close {:.4} reclaimed",
                    zone_lo, zone_hi, close
                ),
                weight: 0.14,
            });
            why.push(WhyPoint {
                short: "EMA".to_string(),
                detail: format!(
                    "ema_fast={:.4} ema_slow={:.4} ema_zone_lo={:.4} ema_zone_hi={:.4} ema_mid={:.4}",
                    ema_f, ema_s, zone_lo, zone_hi, zone_mid
                ),
                weight: 0.08,
            });
            why.push(WhyPoint {
                short: "RSI".to_string(),
                detail: format!("rsi_14={:.1}", rsi),
                weight: 0.06,
            });
            why.push(WhyPoint {
                short: "Levels".to_string(),
                detail: format!("inv={:.4} tgt={:.4}", inv, tgt),
                weight: 0.06,
            });

            // Structured overlays (no parsing required in GUI)
            let mut overlays = base_overlays.clone();
            overlays.push(PatternOverlay::HLine {
                kind: PatternOverlayKind::Invalidation,
                label: format!("INV {:.4}", inv),
                price: inv,
            });
            overlays.push(PatternOverlay::HLine {
                kind: PatternOverlayKind::Target,
                label: format!("TGT {:.4}", tgt),
                price: tgt,
            });

            let mut det = Detection::from_raw(
                "EMA Pullback",
                Bias::Bullish,
                raw,
                cal,
                Some(format!("Invalidate < {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            );
            det.overlays = overlays;
            return Some(det);
        }
    }

    // --- Bearish pullback ---
    {
        let trend_dn = slope < -0.00025;
        let rejected = close <= zone_lo - 0.05 * atr; // rejected below zone

        if trend_dn && is_bear && rejected && rsi >= 25.0 && rsi <= 65.0 {
            let prox = ((last.high - zone_lo).max(0.0) / atr) as f32;
            let prox_s = score::clamp01(prox / 1.5);

            let raw = weighted01(&[
                (0.45, trend_s),
                (0.35, prox_s),
                (0.20, score::clamp01(((zone_lo - close) / atr) as f32)),
            ]);

            let inv = zone_hi + 0.75 * atr;
            let tgt = close - 2.00 * atr;

            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Trend".to_string(),
                detail: format!("ema_slope_norm={:.6} trend_s={:.2}", slope, trend_s),
                weight: 0.12,
            });
            why.push(WhyPoint {
                short: "Pullback".to_string(),
                detail: format!(
                    "touched EMA zone [{:.4}..{:.4}], close {:.4} rejected",
                    zone_lo, zone_hi, close
                ),
                weight: 0.14,
            });
            why.push(WhyPoint {
                short: "EMA".to_string(),
                detail: format!(
                    "ema_fast={:.4} ema_slow={:.4} ema_zone_lo={:.4} ema_zone_hi={:.4} ema_mid={:.4}",
                    ema_f, ema_s, zone_lo, zone_hi, zone_mid
                ),
                weight: 0.08,
            });
            why.push(WhyPoint {
                short: "RSI".to_string(),
                detail: format!("rsi_14={:.1}", rsi),
                weight: 0.06,
            });
            why.push(WhyPoint {
                short: "Levels".to_string(),
                detail: format!("inv={:.4} tgt={:.4}", inv, tgt),
                weight: 0.06,
            });

            // Structured overlays (no parsing required in GUI)
            let mut overlays = base_overlays;
            overlays.push(PatternOverlay::HLine {
                kind: PatternOverlayKind::Invalidation,
                label: format!("INV {:.4}", inv),
                price: inv,
            });
            overlays.push(PatternOverlay::HLine {
                kind: PatternOverlayKind::Target,
                label: format!("TGT {:.4}", tgt),
                price: tgt,
            });

            let mut det = Detection::from_raw(
                "EMA Pullback",
                Bias::Bearish,
                raw,
                cal,
                Some(format!("Invalidate > {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            );
            det.overlays = overlays;
            return Some(det);
        }
    }

    None
}