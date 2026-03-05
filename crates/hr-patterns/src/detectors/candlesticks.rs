// crates/hr-patterns/src/detectors/candlesticks.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

/// Candlestick pattern suite (conservative).
/// Returns multiple possible detections; the caller will pick best by normalized confidence.
pub fn detect_all(ctx: &PatternContext) -> Vec<Detection> {
    let mut out = Vec::new();

    let n = ctx.candles.len();
    if n < 3 {
        return out;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return out;
    }

    let last = ctx.last().unwrap();
    let prev1 = ctx.prev(1).unwrap();

    let close = ctx.close();
    let tol = (0.08 * atr).max(0.0012 * close); // small “containment” tolerance

    let (rh, rl) = ctx.recent_high_low(36);
    let near_high = ((close - rh).abs() / close.max(1e-9)) < 0.0030;
    let near_low = ((close - rl).abs() / close.max(1e-9)) < 0.0030;

    // Shared helpers
    let body_last = PatternContext::body_of(last);
    let rng_last = PatternContext::range_of(last).max(1e-12);
    let uw_last = PatternContext::upper_wick_of(last);
    let lw_last = PatternContext::lower_wick_of(last);

    // -----------------------------------------
    // 1) Engulfing (bull/bear)
    // -----------------------------------------
    {
        let cal = Calibration::new(0.36, 0.88, 1.55);

        // Bullish engulfing
        if PatternContext::is_bear(prev1) && PatternContext::is_bull(last) {
            let body_prev = PatternContext::body_of(prev1).max(1e-12);
            let engulf =
                last.open <= prev1.close + tol && last.close >= prev1.open - tol && body_last >= 0.95 * body_prev;

            if engulf {
                let wick_pen = score::clamp01(((uw_last / atr) as f32) / 1.2);
                let loc_s = if near_low { 1.0 } else { 0.7 };
                let body_s = score::clamp01(((body_last / atr) as f32) / 1.4);

                let raw = weighted01(&[(0.55, body_s), (0.25, loc_s), (0.20, 1.0 - 0.6 * wick_pen)]);
                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "Engulf".to_string(),
                    detail: format!("bull engulf: open<=prev_close and close>=prev_open (tol={:.4})", tol),
                    weight: 0.18,
                });
                why.push(WhyPoint {
                    short: "Body".to_string(),
                    detail: format!("body/atr={:.2} loc_near_low={}", (body_last / atr), near_low),
                    weight: 0.12,
                });

                let inv = rl - 0.35 * atr;
                let tgt = close + 1.6 * atr;
                let sig = prev1.low.min(last.low);
                let t0 = prev1.ts_epoch_secs;
                let t1 = last.ts_epoch_secs + last.timeframe.secs();
                let zlo = prev1.low.min(last.low);
                let zhi = prev1.high.max(last.high);

                let mut det = Detection::from_raw(
                    "Bullish Engulfing",
                    Bias::Bullish,
                    raw,
                    cal,
                    Some(format!("Invalidate < {:.4}", inv)),
                    Some(format!("Target ~ {:.4}", tgt)),
                    why,
                );
                det.overlays = vec![
                    PatternOverlay::zone(PatternOverlayKind::Guide, "ENGULF".to_string(), t0, t1, zlo, zhi),
                    PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                    PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                    PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                ];
                out.push(det);
            }
        }

        // Bearish engulfing
        if PatternContext::is_bull(prev1) && PatternContext::is_bear(last) {
            let body_prev = PatternContext::body_of(prev1).max(1e-12);
            let engulf =
                last.open >= prev1.close - tol && last.close <= prev1.open + tol && body_last >= 0.95 * body_prev;

            if engulf {
                let wick_pen = score::clamp01(((lw_last / atr) as f32) / 1.2);
                let loc_s = if near_high { 1.0 } else { 0.7 };
                let body_s = score::clamp01(((body_last / atr) as f32) / 1.4);

                let raw = weighted01(&[(0.55, body_s), (0.25, loc_s), (0.20, 1.0 - 0.6 * wick_pen)]);
                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "Engulf".to_string(),
                    detail: format!("bear engulf: open>=prev_close and close<=prev_open (tol={:.4})", tol),
                    weight: 0.18,
                });
                why.push(WhyPoint {
                    short: "Body".to_string(),
                    detail: format!("body/atr={:.2} loc_near_high={}", (body_last / atr), near_high),
                    weight: 0.12,
                });

                let inv = rh + 0.35 * atr;
                let tgt = close - 1.6 * atr;
                let sig = prev1.high.max(last.high);
                let t0 = prev1.ts_epoch_secs;
                let t1 = last.ts_epoch_secs + last.timeframe.secs();
                let zlo = prev1.low.min(last.low);
                let zhi = prev1.high.max(last.high);

                let mut det = Detection::from_raw(
                    "Bearish Engulfing",
                    Bias::Bearish,
                    raw,
                    cal,
                    Some(format!("Invalidate > {:.4}", inv)),
                    Some(format!("Target ~ {:.4}", tgt)),
                    why,
                );
                det.overlays = vec![
                    PatternOverlay::zone(PatternOverlayKind::Guide, "ENGULF".to_string(), t0, t1, zlo, zhi),
                    PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                    PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                    PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                ];
                out.push(det);
            }
        }
    }

    // -----------------------------------------
    // 2) Hammer / Shooting Star
    // -----------------------------------------
    {
        let cal = Calibration::new(0.35, 0.86, 1.65);

        let body_frac = (body_last / rng_last).clamp(0.0, 1.0);
        let lw_ratio = if body_last < 1e-12 { 9.0 } else { lw_last / body_last };
        let uw_ratio = if body_last < 1e-12 { 9.0 } else { uw_last / body_last };

        // Hammer: long lower wick, small upper wick, body near top
        if body_frac <= 0.38 && lw_ratio >= 1.8 && uw_ratio <= 0.9 {
            let close_pos = (last.close - last.low) / rng_last;
            if close_pos >= 0.60 {
                let wick_s = score::clamp01(((lw_ratio as f32) - 1.6) / 2.2);

                let loc_s = if near_low { 1.0 } else { 0.75 };
                let raw = weighted01(&[(0.55, wick_s), (0.25, loc_s), (0.20, 1.0 - body_frac as f32)]);
                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "Shape".to_string(),
                    detail: format!(
                        "hammer: body_frac={:.2} lw/body={:.2} uw/body={:.2}",
                        body_frac, lw_ratio, uw_ratio
                    ),
                    weight: 0.16,
                });
                why.push(WhyPoint {
                    short: "Level".to_string(),
                    detail: format!("near_low={} close_pos={:.2}", near_low, close_pos),
                    weight: 0.10,
                });

                let inv = last.low - 0.25 * atr;
                let tgt = close + 1.4 * atr;
                let sig = last.low;
                let t0 = last.ts_epoch_secs;
                let t1 = last.ts_epoch_secs + last.timeframe.secs();
                let zlo = last.low;
                let zhi = last.high;

                let mut det = Detection::from_raw(
                    "Hammer",
                    Bias::Bullish,
                    raw,
                    cal,
                    Some(format!("Invalidate < {:.4}", inv)),
                    Some(format!("Target ~ {:.4}", tgt)),
                    why,
                );
                det.overlays = vec![
                    PatternOverlay::zone(PatternOverlayKind::Guide, "HAMMER".to_string(), t0, t1, zlo, zhi),
                    PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                    PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                    PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                ];
                out.push(det);
            }
        }

        // Shooting star: long upper wick, small lower wick, body near bottom
        if body_frac <= 0.38 && uw_ratio >= 1.8 && lw_ratio <= 0.9 {
            let close_pos = (last.high - last.close) / rng_last;
            if close_pos >= 0.60 {
                let wick_s = score::clamp01(((uw_ratio as f32) - 1.6) / 2.2);

                let loc_s = if near_high { 1.0 } else { 0.75 };
                let raw = weighted01(&[(0.55, wick_s), (0.25, loc_s), (0.20, 1.0 - body_frac as f32)]);
                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "Shape".to_string(),
                    detail: format!(
                        "shooting star: body_frac={:.2} uw/body={:.2} lw/body={:.2}",
                        body_frac, uw_ratio, lw_ratio
                    ),
                    weight: 0.16,
                });
                why.push(WhyPoint {
                    short: "Level".to_string(),
                    detail: format!("near_high={} close_pos={:.2}", near_high, close_pos),
                    weight: 0.10,
                });

                let inv = last.high + 0.25 * atr;
                let tgt = close - 1.4 * atr;
                let sig = last.high;
                let t0 = last.ts_epoch_secs;
                let t1 = last.ts_epoch_secs + last.timeframe.secs();
                let zlo = last.low;
                let zhi = last.high;

                let mut det = Detection::from_raw(
                    "Shooting Star",
                    Bias::Bearish,
                    raw,
                    cal,
                    Some(format!("Invalidate > {:.4}", inv)),
                    Some(format!("Target ~ {:.4}", tgt)),
                    why,
                );
                det.overlays = vec![
                    PatternOverlay::zone(PatternOverlayKind::Guide, "SHOOT".to_string(), t0, t1, zlo, zhi),
                    PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                    PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                    PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                ];
                out.push(det);
            }
        }
    }

    // -----------------------------------------
    // 3) Morning Star / Evening Star (3-candle)
    // -----------------------------------------
    {
        let cal = Calibration::new(0.36, 0.90, 1.60);

        if n >= 5 {
            let c0 = ctx.prev(2).unwrap();
            let c1 = ctx.prev(1).unwrap();
            let c2 = last;

            let b0 = PatternContext::body_of(c0);
            let b1 = PatternContext::body_of(c1);
            let b2 = PatternContext::body_of(c2);

            let rng0 = PatternContext::range_of(c0).max(1e-12);
            let rng1 = PatternContext::range_of(c1).max(1e-12);

            let small_mid = (b1 / rng1) <= 0.35;
            let mid0 = (c0.open + c0.close) * 0.5;

            // Morning Star
            if PatternContext::is_bear(c0) && small_mid && PatternContext::is_bull(c2) {
                let closes_above = c2.close >= mid0;
                let step_down = c1.low <= c0.close - 0.10 * atr;

                if closes_above && step_down {
                    let size_s = score::clamp01(((b2 / atr) as f32) / 1.4);
                    let loc_s = if near_low { 1.0 } else { 0.75 };
                    let structure_s = score::clamp01(((b0 / rng0) as f32).min(1.0));

                    let raw = weighted01(&[(0.45, structure_s), (0.35, size_s), (0.20, loc_s)]);
                    let mut why = Vec::new();
                    why.push(WhyPoint {
                        short: "3-Bar".to_string(),
                        detail: format!(
                            "morning star: mid small={}, close>=mid0={} step_down={}",
                            small_mid, closes_above, step_down
                        ),
                        weight: 0.16,
                    });

                    let inv = rl - 0.35 * atr;
                    let tgt = c2.close + 1.8 * atr;
                    let sig = mid0;
                    let t0 = c0.ts_epoch_secs;
                    let t1 = c2.ts_epoch_secs + c2.timeframe.secs();
                    let zlo = c0.low.min(c1.low).min(c2.low);
                    let zhi = c0.high.max(c1.high).max(c2.high);

                    let mut det = Detection::from_raw(
                        "Morning Star",
                        Bias::Bullish,
                        raw,
                        cal,
                        Some(format!("Invalidate < {:.4}", inv)),
                        Some(format!("Target ~ {:.4}", tgt)),
                        why,
                    );
                    det.overlays = vec![
                        PatternOverlay::zone(PatternOverlayKind::Guide, "MSTAR".to_string(), t0, t1, zlo, zhi),
                        PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                        PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                        PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                    ];
                    out.push(det);
                }
            }

            // Evening Star
            if PatternContext::is_bull(c0) && small_mid && PatternContext::is_bear(c2) {
                let closes_below = c2.close <= mid0;
                let step_up = c1.high >= c0.close + 0.10 * atr;

                if closes_below && step_up {
                    let size_s = score::clamp01(((b2 / atr) as f32) / 1.4);
                    let loc_s = if near_high { 1.0 } else { 0.75 };
                    let structure_s = score::clamp01(((b0 / rng0) as f32).min(1.0));

                    let raw = weighted01(&[(0.45, structure_s), (0.35, size_s), (0.20, loc_s)]);
                    let mut why = Vec::new();
                    why.push(WhyPoint {
                        short: "3-Bar".to_string(),
                        detail: format!(
                            "evening star: mid small={}, close<=mid0={} step_up={}",
                            small_mid, closes_below, step_up
                        ),
                        weight: 0.16,
                    });

                    let inv = rh + 0.35 * atr;
                    let tgt = c2.close - 1.8 * atr;
                    let sig = mid0;
                    let t0 = c0.ts_epoch_secs;
                    let t1 = c2.ts_epoch_secs + c2.timeframe.secs();
                    let zlo = c0.low.min(c1.low).min(c2.low);
                    let zhi = c0.high.max(c1.high).max(c2.high);

                    let mut det = Detection::from_raw(
                        "Evening Star",
                        Bias::Bearish,
                        raw,
                        cal,
                        Some(format!("Invalidate > {:.4}", inv)),
                        Some(format!("Target ~ {:.4}", tgt)),
                        why,
                    );
                    det.overlays = vec![
                        PatternOverlay::zone(PatternOverlayKind::Guide, "ESTAR".to_string(), t0, t1, zlo, zhi),
                        PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                        PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                        PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                    ];
                    out.push(det);
                }
            }
        }
    }

    // -----------------------------------------
    // 4) Three White Soldiers / Three Black Crows
    // -----------------------------------------
    {
        let cal = Calibration::new(0.34, 0.86, 1.75);

        if n >= 4 {
            let a = ctx.prev(2).unwrap();
            let b = ctx.prev(1).unwrap();
            let c = last;

            let bull = PatternContext::is_bull(a) && PatternContext::is_bull(b) && PatternContext::is_bull(c);
            let bear = PatternContext::is_bear(a) && PatternContext::is_bear(b) && PatternContext::is_bear(c);

            if bull {
                let b_a = PatternContext::body_of(a);
                let b_b = PatternContext::body_of(b);
                let b_c = PatternContext::body_of(c);
                let avg_body = (b_a + b_b + b_c) / 3.0;

                let w_a = PatternContext::upper_wick_of(a);
                let w_b = PatternContext::upper_wick_of(b);
                let w_c = PatternContext::upper_wick_of(c);

                let closes_up = b.close > a.close && c.close > b.close;
                let bodies_ok = avg_body >= 0.35 * atr;
                let wicks_ok = (w_a + w_b + w_c) <= 0.9 * atr;

                if closes_up && bodies_ok && wicks_ok {
                    let body_s = score::clamp01(((avg_body / atr) as f32) / 1.0);
                    let loc_s = if near_low { 1.0 } else { 0.75 };

                    let raw = weighted01(&[(0.60, body_s), (0.25, 1.0), (0.15, loc_s)]);
                    let mut why = Vec::new();
                    why.push(WhyPoint {
                        short: "Run".to_string(),
                        detail: format!(
                            "3 soldiers: closes_up={} avg_body/atr={:.2} wicks_sum/atr={:.2}",
                            closes_up,
                            avg_body / atr,
                            (w_a + w_b + w_c) / atr
                        ),
                        weight: 0.16,
                    });

                    let inv = rl - 0.30 * atr;
                    let tgt = c.close + 2.0 * atr;
                    let sig = a.low.min(b.low).min(c.low);
                    let t0 = a.ts_epoch_secs;
                    let t1 = c.ts_epoch_secs + c.timeframe.secs();
                    let zlo = a.low.min(b.low).min(c.low);
                    let zhi = a.high.max(b.high).max(c.high);

                    let mut det = Detection::from_raw(
                        "Three White Soldiers",
                        Bias::Bullish,
                        raw,
                        cal,
                        Some(format!("Invalidate < {:.4}", inv)),
                        Some(format!("Target ~ {:.4}", tgt)),
                        why,
                    );
                    det.overlays = vec![
                        PatternOverlay::zone(PatternOverlayKind::Guide, "3WS".to_string(), t0, t1, zlo, zhi),
                        PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                        PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                        PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                    ];
                    out.push(det);
                }
            }

            if bear {
                let b_a = PatternContext::body_of(a);
                let b_b = PatternContext::body_of(b);
                let b_c = PatternContext::body_of(c);
                let avg_body = (b_a + b_b + b_c) / 3.0;

                let w_a = PatternContext::lower_wick_of(a);
                let w_b = PatternContext::lower_wick_of(b);
                let w_c = PatternContext::lower_wick_of(c);

                let closes_dn = b.close < a.close && c.close < b.close;
                let bodies_ok = avg_body >= 0.35 * atr;
                let wicks_ok = (w_a + w_b + w_c) <= 0.9 * atr;

                if closes_dn && bodies_ok && wicks_ok {
                    let body_s = score::clamp01(((avg_body / atr) as f32) / 1.0);
                    let loc_s = if near_high { 1.0 } else { 0.75 };

                    let raw = weighted01(&[(0.60, body_s), (0.25, 1.0), (0.15, loc_s)]);
                    let mut why = Vec::new();
                    why.push(WhyPoint {
                        short: "Run".to_string(),
                        detail: format!(
                            "3 crows: closes_dn={} avg_body/atr={:.2} wicks_sum/atr={:.2}",
                            closes_dn,
                            avg_body / atr,
                            (w_a + w_b + w_c) / atr
                        ),
                        weight: 0.16,
                    });

                    let inv = rh + 0.30 * atr;
                    let tgt = c.close - 2.0 * atr;
                    let sig = a.high.max(b.high).max(c.high);
                    let t0 = a.ts_epoch_secs;
                    let t1 = c.ts_epoch_secs + c.timeframe.secs();
                    let zlo = a.low.min(b.low).min(c.low);
                    let zhi = a.high.max(b.high).max(c.high);

                    let mut det = Detection::from_raw(
                        "Three Black Crows",
                        Bias::Bearish,
                        raw,
                        cal,
                        Some(format!("Invalidate > {:.4}", inv)),
                        Some(format!("Target ~ {:.4}", tgt)),
                        why,
                    );
                    det.overlays = vec![
                        PatternOverlay::zone(PatternOverlayKind::Guide, "3BC".to_string(), t0, t1, zlo, zhi),
                        PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                        PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                        PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                    ];
                    out.push(det);
                }
            }
        }
    }

    // -----------------------------------------
    // 5) Doji reversal at extremes (very conservative)
    // -----------------------------------------
    {
        let cal = Calibration::new(0.34, 0.82, 2.0);

        let body_frac = (body_last / rng_last).clamp(0.0, 1.0);
        let is_doji = body_frac <= 0.12 && rng_last >= 0.35 * atr;

        if is_doji && near_low {
            let raw = weighted01(&[(0.60, 1.0 - body_frac as f32), (0.40, 1.0)]);
            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Doji".to_string(),
                detail: format!("doji near low: body_frac={:.2} near_low=true", body_frac),
                weight: 0.14,
            });

            let inv = rl - 0.25 * atr;
            let tgt = close + 1.2 * atr;
            let sig = last.low;
            let t0 = last.ts_epoch_secs;
            let t1 = last.ts_epoch_secs + last.timeframe.secs();
            let zlo = last.low;
            let zhi = last.high;

            let mut det = Detection::from_raw(
                "Doji Reversal",
                Bias::Bullish,
                raw,
                cal,
                Some(format!("Invalidate < {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            );
            det.overlays = vec![
                PatternOverlay::zone(PatternOverlayKind::Guide, "DOJI".to_string(), t0, t1, zlo, zhi),
                PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
            ];
            out.push(det);
        }

        if is_doji && near_high {
            let raw = weighted01(&[(0.60, 1.0 - body_frac as f32), (0.40, 1.0)]);
            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Doji".to_string(),
                detail: format!("doji near high: body_frac={:.2} near_high=true", body_frac),
                weight: 0.14,
            });

            let inv = rh + 0.25 * atr;
            let tgt = close - 1.2 * atr;
            let sig = last.high;
            let t0 = last.ts_epoch_secs;
            let t1 = last.ts_epoch_secs + last.timeframe.secs();
            let zlo = last.low;
            let zhi = last.high;

            let mut det = Detection::from_raw(
                "Doji Reversal",
                Bias::Bearish,
                raw,
                cal,
                Some(format!("Invalidate > {:.4}", inv)),
                Some(format!("Target ~ {:.4}", tgt)),
                why,
            );
            det.overlays = vec![
                PatternOverlay::zone(PatternOverlayKind::Guide, "DOJI".to_string(), t0, t1, zlo, zhi),
                PatternOverlay::hline(PatternOverlayKind::Level, format!("SIG {:.4}", sig), sig),
                PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
            ];
            out.push(det);
        }
    }

    out
}

/// Convenience: return the single best candlestick detection (if any).
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let mut best: Option<Detection> = None;
    for d in detect_all(ctx) {
        match &best {
            None => best = Some(d),
            Some(b) => {
                if d.confidence > b.confidence {
                    best = Some(d);
                }
            }
        }
    }
    best
}