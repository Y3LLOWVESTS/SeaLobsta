// crates/hr-patterns/src/detectors/candlesticks.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, WhyPoint};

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

                out.push(Detection::from_raw(
                    "Bullish Engulfing",
                    Bias::Bullish,
                    raw,
                    cal,
                    Some(format!("Invalidate < {:.4}", (rl - 0.35 * atr))),
                    Some(format!("Target ~ {:.4}", (close + 1.6 * atr))),
                    why,
                ));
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

                out.push(Detection::from_raw(
                    "Bearish Engulfing",
                    Bias::Bearish,
                    raw,
                    cal,
                    Some(format!("Invalidate > {:.4}", (rh + 0.35 * atr))),
                    Some(format!("Target ~ {:.4}", (close - 1.6 * atr))),
                    why,
                ));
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
                // FIX: only compute wick_s once (no unused variable)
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

                out.push(Detection::from_raw(
                    "Hammer",
                    Bias::Bullish,
                    raw,
                    cal,
                    Some(format!("Invalidate < {:.4}", (last.low - 0.25 * atr))),
                    Some(format!("Target ~ {:.4}", (close + 1.4 * atr))),
                    why,
                ));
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

                out.push(Detection::from_raw(
                    "Shooting Star",
                    Bias::Bearish,
                    raw,
                    cal,
                    Some(format!("Invalidate > {:.4}", (last.high + 0.25 * atr))),
                    Some(format!("Target ~ {:.4}", (close - 1.4 * atr))),
                    why,
                ));
            }
        }
    }

    // -----------------------------------------
    // 3) Morning Star / Evening Star (3-candle)
    // -----------------------------------------
    if n >= 5 {
        let c0 = ctx.prev(2).unwrap(); // older
        let c1 = ctx.prev(1).unwrap();
        let c2 = ctx.last().unwrap();

        let cal = Calibration::new(0.36, 0.87, 1.70);

        let b0 = PatternContext::body_of(c0);
        let b1 = PatternContext::body_of(c1);
        let b2 = PatternContext::body_of(c2);

        let rng0 = PatternContext::range_of(c0).max(1e-12);
        let rng1 = PatternContext::range_of(c1).max(1e-12);

        let small_mid = (b1 / rng1) <= 0.35;

        // Morning star: bearish -> small indecision -> bullish close above midpoint of first body
        if PatternContext::is_bear(c0) && small_mid && PatternContext::is_bull(c2) {
            let mid0 = (c0.open + c0.close) * 0.5;
            let closes_above = c2.close >= mid0;
            let step_down = c1.low <= c0.close - 0.10 * atr;
            if closes_above && step_down {
                let raw = weighted01(&[
                    (0.45, score::clamp01(((b2 / atr) as f32) / 1.4)),
                    (0.25, if near_low { 1.0 } else { 0.75 }),
                    (0.30, score::clamp01((b0 / rng0) as f32)),
                ]);

                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "3-Bar".to_string(),
                    detail: format!(
                        "morning star: mid small={}, close>=mid0={}, step_down={}",
                        small_mid, closes_above, step_down
                    ),
                    weight: 0.18,
                });

                out.push(Detection::from_raw(
                    "Morning Star",
                    Bias::Bullish,
                    raw,
                    cal,
                    Some(format!("Invalidate < {:.4}", (rl - 0.35 * atr))),
                    Some(format!("Target ~ {:.4}", (c2.close + 1.8 * atr))),
                    why,
                ));
            }
        }

        // Evening star: bullish -> small -> bearish close below midpoint of first body
        if PatternContext::is_bull(c0) && small_mid && PatternContext::is_bear(c2) {
            let mid0 = (c0.open + c0.close) * 0.5;
            let closes_below = c2.close <= mid0;
            let step_up = c1.high >= c0.close + 0.10 * atr;
            if closes_below && step_up {
                let raw = weighted01(&[
                    (0.45, score::clamp01(((b2 / atr) as f32) / 1.4)),
                    (0.25, if near_high { 1.0 } else { 0.75 }),
                    (0.30, score::clamp01((b0 / rng0) as f32)),
                ]);

                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "3-Bar".to_string(),
                    detail: format!(
                        "evening star: mid small={}, close<=mid0={}, step_up={}",
                        small_mid, closes_below, step_up
                    ),
                    weight: 0.18,
                });

                out.push(Detection::from_raw(
                    "Evening Star",
                    Bias::Bearish,
                    raw,
                    cal,
                    Some(format!("Invalidate > {:.4}", (rh + 0.35 * atr))),
                    Some(format!("Target ~ {:.4}", (c2.close - 1.8 * atr))),
                    why,
                ));
            }
        }
    }

    // -----------------------------------------
    // 4) Three Soldiers / Three Black Crows
    // -----------------------------------------
    if n >= 4 {
        let a = ctx.prev(2).unwrap();
        let b = ctx.prev(1).unwrap();
        let c = ctx.last().unwrap();

        let cal = Calibration::new(0.36, 0.86, 1.80);

        // Three white soldiers: 3 bullish closes stepping up
        if PatternContext::is_bull(a) && PatternContext::is_bull(b) && PatternContext::is_bull(c) {
            let step = b.close > a.close && c.close > b.close;
            let bodies_ok = PatternContext::body_of(a) > 0.25 * atr
                && PatternContext::body_of(b) > 0.25 * atr
                && PatternContext::body_of(c) > 0.25 * atr;

            if step && bodies_ok {
                let raw = weighted01(&[
                    (0.50, 1.0),
                    (0.25, if ctx.slope() > 0.0 { 1.0 } else { 0.7 }),
                    (0.25, if near_low { 0.9 } else { 0.7 }),
                ]);

                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "3-Up".to_string(),
                    detail: "three bullish candles with rising closes".to_string(),
                    weight: 0.16,
                });

                out.push(Detection::from_raw(
                    "Three White Soldiers",
                    Bias::Bullish,
                    raw,
                    cal,
                    Some(format!("Invalidate < {:.4}", (rl - 0.30 * atr))),
                    Some(format!("Target ~ {:.4}", (c.close + 2.0 * atr))),
                    why,
                ));
            }
        }

        // Three black crows: 3 bearish closes stepping down
        if PatternContext::is_bear(a) && PatternContext::is_bear(b) && PatternContext::is_bear(c) {
            let step = b.close < a.close && c.close < b.close;
            let bodies_ok = PatternContext::body_of(a) > 0.25 * atr
                && PatternContext::body_of(b) > 0.25 * atr
                && PatternContext::body_of(c) > 0.25 * atr;

            if step && bodies_ok {
                let raw = weighted01(&[
                    (0.50, 1.0),
                    (0.25, if ctx.slope() < 0.0 { 1.0 } else { 0.7 }),
                    (0.25, if near_high { 0.9 } else { 0.7 }),
                ]);

                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "3-Down".to_string(),
                    detail: "three bearish candles with falling closes".to_string(),
                    weight: 0.16,
                });

                out.push(Detection::from_raw(
                    "Three Black Crows",
                    Bias::Bearish,
                    raw,
                    cal,
                    Some(format!("Invalidate > {:.4}", (rh + 0.30 * atr))),
                    Some(format!("Target ~ {:.4}", (c.close - 2.0 * atr))),
                    why,
                ));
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

            out.push(Detection::from_raw(
                "Doji Reversal",
                Bias::Bullish,
                raw,
                cal,
                Some(format!("Invalidate < {:.4}", (rl - 0.25 * atr))),
                Some(format!("Target ~ {:.4}", (close + 1.2 * atr))),
                why,
            ));
        } else if is_doji && near_high {
            let raw = weighted01(&[(0.60, 1.0 - body_frac as f32), (0.40, 1.0)]);
            let mut why = Vec::new();
            why.push(WhyPoint {
                short: "Doji".to_string(),
                detail: format!("doji near high: body_frac={:.2} near_high=true", body_frac),
                weight: 0.14,
            });

            out.push(Detection::from_raw(
                "Doji Reversal",
                Bias::Bearish,
                raw,
                cal,
                Some(format!("Invalidate > {:.4}", (rh + 0.25 * atr))),
                Some(format!("Target ~ {:.4}", (close - 1.2 * atr))),
                why,
            ));
        }
    }

    out
}

/// Convenience: return the single best candlestick detection (if any).
/// This is useful when you want "one label" behavior, but the registry normally
/// prefers `detect_all()` so candlestick patterns can compete fairly.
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