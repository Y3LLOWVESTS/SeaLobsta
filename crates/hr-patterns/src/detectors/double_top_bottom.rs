// crates/hr-patterns/src/detectors/double_top_bottom.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, Candle, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

/// Detector: Double Top / Double Bottom.
/// Goal: operator-trustworthy "rejection at level" detector that works
/// without a full swing graph (yet).
///
/// Heuristic (conservative):
/// - Two distinct touches of a recent extreme within ATR-based tolerance
/// - Meaningful move away between touches (neckline depth)
/// - The most recent candle shows rejection (close away from the level)
///
/// Scoring model (raw_score 0..1):
/// - depth_s: neckline depth in ATR
/// - react_s: rejection magnitude in ATR
/// - sep_s: separation in candles
/// - range_s: prefers ranging regime (low EMA slope)
/// - volatility penalty: high ATR% reduces score
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 24 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    // Work on a bounded window for stability.
    let lookback = 60.min(n);
    let start = n - lookback;

    let close = ctx.close();
    // Tolerance: mostly ATR, with a tiny % fallback.
    let tol = (0.35 * atr).max(0.0015 * close);
    let min_sep = 6usize; // avoid counting micro-wiggles as "two touches"

    let last = ctx.last()?;

    // Calibration: Double patterns are more "mean-reversion"; keep them conservative.
    let cal = Calibration::new(0.44, 0.91, 1.7);

    // --- Double Top (bearish)
    {
        let (hi, _lo) = ctx.recent_high_low(lookback);
        let last_touch = last.high >= hi - tol;
        let rejected = last.close <= hi - 0.25 * atr;

        if last_touch && rejected {
            if let Some((prev_idx, last_idx)) =
                find_two_touches_high(&ctx.candles[start..], start, hi, tol, min_sep)
            {
                if last_idx > prev_idx + 1 {
                    let neckline = min_low_between(ctx.candles, prev_idx + 1, last_idx);
                    let depth = hi - neckline;

                    if depth >= 0.90 * atr {
                        let reaction = hi - last.close;
                        let sep = (last_idx - prev_idx) as f64;

                        let (raw, mut why_extra) = score_double(ctx, depth, reaction, sep);

                        let inv = hi + 0.60 * atr;
                        let tgt = neckline;

                        let mut why = Vec::new();
                        why.push(WhyPoint {
                            short: "Touches".to_string(),
                            detail: format!(
                                "two touches near {:.4} (tol {:.4}), sep {} candles",
                                hi,
                                tol,
                                last_idx.saturating_sub(prev_idx)
                            ),
                            weight: 0.22,
                        });
                        why.push(WhyPoint {
                            short: "Neckline".to_string(),
                            detail: format!(
                                "neckline {:.4} (depth {:.2} ATR)",
                                neckline,
                                depth / atr
                            ),
                            weight: 0.18,
                        });
                        why.push(WhyPoint {
                            short: "Reject".to_string(),
                            detail: format!(
                                "last close {:.4} (rejection {:.2} ATR)",
                                last.close,
                                (hi - last.close) / atr
                            ),
                            weight: 0.18,
                        });
                        why.append(&mut why_extra);

                        let mut det = Detection::from_raw(
                            "Double Top",
                            Bias::Bearish,
                            raw,
                            cal,
                            Some(format!("Invalidate > {:.4}", inv)),
                            Some(format!("Target ~ {:.4}", tgt)),
                            why,
                        );

                        // Structured overlays (no parsing required in GUI)
                        let t0 = ts_at(ctx.candles, prev_idx);
                        let t1 = last.ts_epoch_secs.max(t0 + 1);
                        det.overlays = vec![
                            PatternOverlay::zone(
                                PatternOverlayKind::Guide,
                                "TOP ZONE".to_string(),
                                t0,
                                t1,
                                hi - tol,
                                hi + tol,
                            ),
                            PatternOverlay::hline(
                                PatternOverlayKind::Level,
                                format!("NECK {:.4}", neckline),
                                neckline,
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
                        ];

                        return Some(det);
                    }
                }
            }
        }
    }

    // --- Double Bottom (bullish)
    {
        let (_hi, lo) = ctx.recent_high_low(lookback);
        let last_touch = last.low <= lo + tol;
        let rejected = last.close >= lo + 0.25 * atr;

        if last_touch && rejected {
            if let Some((prev_idx, last_idx)) =
                find_two_touches_low(&ctx.candles[start..], start, lo, tol, min_sep)
            {
                if last_idx > prev_idx + 1 {
                    let mid_high = max_high_between(ctx.candles, prev_idx + 1, last_idx);
                    let depth = mid_high - lo;

                    if depth >= 0.90 * atr {
                        let reaction = last.close - lo;
                        let sep = (last_idx - prev_idx) as f64;

                        let (raw, mut why_extra) = score_double(ctx, depth, reaction, sep);

                        let inv = lo - 0.60 * atr;
                        let tgt = mid_high;

                        let mut why = Vec::new();
                        why.push(WhyPoint {
                            short: "Touches".to_string(),
                            detail: format!(
                                "two touches near {:.4} (tol {:.4}), sep {} candles",
                                lo,
                                tol,
                                last_idx.saturating_sub(prev_idx)
                            ),
                            weight: 0.22,
                        });
                        why.push(WhyPoint {
                            short: "Mid".to_string(),
                            detail: format!(
                                "mid-high {:.4} (depth {:.2} ATR)",
                                mid_high,
                                depth / atr
                            ),
                            weight: 0.18,
                        });
                        why.push(WhyPoint {
                            short: "Reject".to_string(),
                            detail: format!(
                                "last close {:.4} (bounce {:.2} ATR)",
                                last.close,
                                (last.close - lo) / atr
                            ),
                            weight: 0.18,
                        });
                        why.append(&mut why_extra);

                        let mut det = Detection::from_raw(
                            "Double Bottom",
                            Bias::Bullish,
                            raw,
                            cal,
                            Some(format!("Invalidate < {:.4}", inv)),
                            Some(format!("Target ~ {:.4}", tgt)),
                            why,
                        );

                        let t0 = ts_at(ctx.candles, prev_idx);
                        let t1 = last.ts_epoch_secs.max(t0 + 1);
                        det.overlays = vec![
                            PatternOverlay::zone(
                                PatternOverlayKind::Guide,
                                "BOT ZONE".to_string(),
                                t0,
                                t1,
                                lo - tol,
                                lo + tol,
                            ),
                            PatternOverlay::hline(
                                PatternOverlayKind::Level,
                                format!("MID {:.4}", mid_high),
                                mid_high,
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
                        ];

                        return Some(det);
                    }
                }
            }
        }
    }

    None
}

fn score_double(ctx: &PatternContext, depth: f64, reaction: f64, sep: f64) -> (f32, Vec<WhyPoint>) {
    let atr = ctx.atr().max(1e-9);
    let slope_abs = ctx.fs.ema_slope_norm.abs() as f32;
    let atr_pct = ctx.fs.atr_pct as f32;

    let depth_s = score::clamp01(((depth / atr) as f32 - 0.8) / 1.2);
    let react_s = score::clamp01(((reaction / atr) as f32) / 1.2);
    let sep_s = score::clamp01((sep as f32) / 30.0);

    // Prefer ranging: lower slope => higher score.
    let range_s = score::clamp01(1.0 - (slope_abs / 0.0012));

    // Volatility penalty: very volatile environments make "double" less clean.
    let vol_pen = score::clamp01((atr_pct / 0.03).max(0.0));

    // Raw score:
    let raw = weighted01(&[
        (0.30, depth_s),
        (0.25, react_s),
        (0.20, sep_s),
        (0.25, range_s),
        // penalty applied by reducing the contribution of "cleanliness"
        (0.15, 1.0 - 0.75 * vol_pen),
    ]);

    let mut why = Vec::new();
    why.push(WhyPoint {
        short: "RangeFit".to_string(),
        detail: format!(
            "depth_s={:.2} react_s={:.2} sep_s={:.2} range_s={:.2}",
            depth_s, react_s, sep_s, range_s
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

fn ts_at(candles: &[Candle], idx: usize) -> u64 {
    candles
        .get(idx)
        .map(|c| c.ts_epoch_secs)
        .unwrap_or_else(|| candles.last().map(|c| c.ts_epoch_secs).unwrap_or(0))
}

fn find_two_touches_high(
    candles: &[Candle],
    offset: usize,
    level: f64,
    tol: f64,
    min_sep: usize,
) -> Option<(usize, usize)> {
    let mut touches: Vec<usize> = Vec::new();
    for (i, c) in candles.iter().enumerate() {
        if c.high >= level - tol {
            touches.push(offset + i);
        }
    }
    if touches.len() < 2 {
        return None;
    }
    let last_idx = *touches.last().unwrap();

    for j in (0..touches.len() - 1).rev() {
        let prev = touches[j];
        if last_idx.saturating_sub(prev) >= min_sep {
            return Some((prev, last_idx));
        }
    }
    None
}

fn find_two_touches_low(
    candles: &[Candle],
    offset: usize,
    level: f64,
    tol: f64,
    min_sep: usize,
) -> Option<(usize, usize)> {
    let mut touches: Vec<usize> = Vec::new();
    for (i, c) in candles.iter().enumerate() {
        if c.low <= level + tol {
            touches.push(offset + i);
        }
    }
    if touches.len() < 2 {
        return None;
    }
    let last_idx = *touches.last().unwrap();

    for j in (0..touches.len() - 1).rev() {
        let prev = touches[j];
        if last_idx.saturating_sub(prev) >= min_sep {
            return Some((prev, last_idx));
        }
    }
    None
}

fn min_low_between(candles: &[Candle], start_idx: usize, end_idx: usize) -> f64 {
    if candles.is_empty() {
        return 0.0;
    }
    let last = candles.len() - 1;
    let a = start_idx.min(last);
    let b = end_idx.min(last);
    if a > b {
        return candles[last].close;
    }

    let mut lo = f64::MAX;
    for c in &candles[a..=b] {
        lo = lo.min(c.low);
    }
    if lo == f64::MAX {
        candles[last].close
    } else {
        lo
    }
}

fn max_high_between(candles: &[Candle], start_idx: usize, end_idx: usize) -> f64 {
    if candles.is_empty() {
        return 0.0;
    }
    let last = candles.len() - 1;
    let a = start_idx.min(last);
    let b = end_idx.min(last);
    if a > b {
        return candles[last].close;
    }

    let mut hi = f64::MIN;
    for c in &candles[a..=b] {
        hi = hi.max(c.high);
    }
    if hi == f64::MIN {
        candles[last].close
    } else {
        hi
    }
}