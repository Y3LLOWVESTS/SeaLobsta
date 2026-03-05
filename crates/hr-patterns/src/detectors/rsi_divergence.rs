// crates/hr-patterns/src/detectors/rsi_divergence.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};
use hr_features::rsi_series;

use super::Detection;

/// RSI divergence detector using fractal pivots:
///
/// Bullish divergence:
/// - price makes lower low (two recent pivot lows)
/// - RSI makes higher low at those pivot indices
///
/// Bearish divergence:
/// - price makes higher high (two recent pivot highs)
/// - RSI makes lower high at those pivot indices
///
/// Conservative: requires the most recent pivot to be fairly recent and price to have started to move away.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 60 {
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

    let prices: Vec<f64> = ctx.candles.iter().map(|c| c.close).collect();
    let rsi = rsi_series(&prices, 14);
    if rsi.len() != prices.len() {
        return None;
    }

    let last = ctx.last()?;
    let close = last.close;

    let cal = Calibration::new(0.46, 0.92, 1.9);

    // --- Bullish divergence (pivot lows) ---
    {
        let (i1, p1) = lows[lows.len() - 2];
        let (i2, p2) = lows[lows.len() - 1];

        // Recency guard: last pivot should not be ancient
        if n.saturating_sub(i2) <= 45 {
            let ll = p2 <= p1 - 0.35 * atr; // lower low
            let r1 = rsi.get(i1).copied().unwrap_or(0.0);
            let r2 = rsi.get(i2).copied().unwrap_or(0.0);
            let rsi_hl = r2 >= r1 + 3.0; // higher RSI low

            // price moving away from the pivot low
            let rebound = close >= p2 + 0.15 * atr;

            if ll && rsi_hl && rebound {
                let price_s = score::clamp01(((p1 - p2) / (1.75 * atr)) as f32);
                let rsi_s = score::clamp01(((r2 - r1) / 12.0) as f32);
                let rebound_s = score::clamp01(((close - p2) / (1.25 * atr)) as f32);

                let raw = weighted01(&[(0.40, price_s), (0.40, rsi_s), (0.20, rebound_s)]);

                let inv = p2 - 0.60 * atr;
                let tgt = close + 1.75 * atr;

                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "Div".to_string(),
                    detail: format!(
                        "Bull div: price LL ({:.4}->{:.4}), RSI HL ({:.1}->{:.1}), rebound={}",
                        p1, p2, r1, r2, rebound
                    ),
                    weight: 0.18,
                });
                why.push(WhyPoint {
                    short: "Pivots".to_string(),
                    detail: format!("idx1={} idx2={} recency={}c", i1, i2, n.saturating_sub(i2)),
                    weight: 0.10,
                });

                let mut det = Detection::from_raw(
                    "RSI Bull Divergence",
                    Bias::Bullish,
                    raw,
                    cal,
                    Some(format!("Invalidate < {:.4}", inv)),
                    Some(format!("Target ~ {:.4}", tgt)),
                    why,
                );

                let t_p1 = ctx.candles.get(i1)?.ts_epoch_secs;
                let t_p2 = ctx.candles.get(i2)?.ts_epoch_secs;

                det.overlays = vec![
                    PatternOverlay::segment(PatternOverlayKind::Guide, "DIV".to_string(), t_p1, p1, t_p2, p2),
                    PatternOverlay::hline(PatternOverlayKind::Level, format!("PIV {:.4}", p2), p2),
                    PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                    PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                ];

                return Some(det);
            }
        }
    }

    // --- Bearish divergence (pivot highs) ---
    {
        let (i1, p1) = highs[highs.len() - 2];
        let (i2, p2) = highs[highs.len() - 1];

        if n.saturating_sub(i2) <= 45 {
            let hh = p2 >= p1 + 0.35 * atr; // higher high
            let r1 = rsi.get(i1).copied().unwrap_or(0.0);
            let r2 = rsi.get(i2).copied().unwrap_or(0.0);
            let rsi_lh = r2 <= r1 - 3.0; // lower RSI high

            let fade = close <= p2 - 0.15 * atr;

            if hh && rsi_lh && fade {
                let price_s = score::clamp01(((p2 - p1) / (1.75 * atr)) as f32);
                let rsi_s = score::clamp01(((r1 - r2) / 12.0) as f32);
                let fade_s = score::clamp01(((p2 - close) / (1.25 * atr)) as f32);

                let raw = weighted01(&[(0.40, price_s), (0.40, rsi_s), (0.20, fade_s)]);

                let inv = p2 + 0.60 * atr;
                let tgt = close - 1.75 * atr;

                let mut why = Vec::new();
                why.push(WhyPoint {
                    short: "Div".to_string(),
                    detail: format!(
                        "Bear div: price HH ({:.4}->{:.4}), RSI LH ({:.1}->{:.1}), fade={}",
                        p1, p2, r1, r2, fade
                    ),
                    weight: 0.18,
                });
                why.push(WhyPoint {
                    short: "Pivots".to_string(),
                    detail: format!("idx1={} idx2={} recency={}c", i1, i2, n.saturating_sub(i2)),
                    weight: 0.10,
                });

                let mut det = Detection::from_raw(
                    "RSI Bear Divergence",
                    Bias::Bearish,
                    raw,
                    cal,
                    Some(format!("Invalidate > {:.4}", inv)),
                    Some(format!("Target ~ {:.4}", tgt)),
                    why,
                );

                let t_p1 = ctx.candles.get(i1)?.ts_epoch_secs;
                let t_p2 = ctx.candles.get(i2)?.ts_epoch_secs;

                det.overlays = vec![
                    PatternOverlay::segment(PatternOverlayKind::Guide, "DIV".to_string(), t_p1, p1, t_p2, p2),
                    PatternOverlay::hline(PatternOverlayKind::Level, format!("PIV {:.4}", p2), p2),
                    PatternOverlay::hline(PatternOverlayKind::Invalidation, format!("INV {:.4}", inv), inv),
                    PatternOverlay::hline(PatternOverlayKind::Target, format!("TGT {:.4}", tgt), tgt),
                ];

                return Some(det);
            }
        }
    }

    None
}