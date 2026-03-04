// crates/hr-patterns/src/detectors/head_shoulders.rs

use crate::context::PatternContext;
use crate::score::{self, weighted01, Calibration};
use hr_core::{Bias, PatternOverlay, PatternOverlayKind, WhyPoint};

use super::Detection;

#[derive(Clone, Copy)]
enum PivotKind {
    High,
    Low,
}

#[derive(Clone, Copy)]
struct Pivot {
    idx: usize,
    px: f64,
    kind: PivotKind,
}

/// Detect Head & Shoulders (bearish) and Inverse H&S (bullish) using simple pivots.
/// Conservative: requires a neckline break on the last close.
pub fn detect(ctx: &PatternContext) -> Option<Detection> {
    let n = ctx.candles.len();
    if n < 60 {
        return None;
    }

    let atr = ctx.atr();
    if atr <= 0.0 {
        return None;
    }

    let lookback = 140usize.min(n);
    let lr = 2usize;

    let highs = ctx.pivot_highs(lookback, lr);
    let lows = ctx.pivot_lows(lookback, lr);

    if highs.len() < 3 || lows.len() < 2 {
        return None;
    }

    // Merge pivots into time-sorted list
    let mut pivs: Vec<Pivot> = Vec::new();
    for (i, px) in highs {
        pivs.push(Pivot { idx: i, px, kind: PivotKind::High });
    }
    for (i, px) in lows {
        pivs.push(Pivot { idx: i, px, kind: PivotKind::Low });
    }
    pivs.sort_by_key(|p| p.idx);

    let last = ctx.last()?;
    let close = last.close;

    let tol_shoulder = (0.55 * atr).max(0.0020 * ctx.close());

    // Calibration: H&S is meaningful but still noisy; keep conservative.
    let cal = Calibration::new(0.46, 0.92, 1.8);

    // -----------------------------
    // Bearish Head & Shoulders
    // -----------------------------
    if let Some(d) = detect_hs_bear(ctx, &pivs, close, atr, tol_shoulder, cal) {
        return Some(d);
    }

    // -----------------------------
    // Bullish Inverse Head & Shoulders
    // -----------------------------
    if let Some(d) = detect_hs_bull(ctx, &pivs, close, atr, tol_shoulder, cal) {
        return Some(d);
    }

    None
}

fn detect_hs_bear(
    ctx: &PatternContext,
    pivs: &[Pivot],
    close: f64,
    atr: f64,
    tol_shoulder: f64,
    cal: Calibration,
) -> Option<Detection> {
    let last_idx = ctx.candles.len().saturating_sub(1);

    // Find pattern sequence: H1 L1 H2 L2 H3
    for i in 0..pivs.len().saturating_sub(4) {
        let p0 = pivs[i];
        let p1 = pivs[i + 1];
        let p2 = pivs[i + 2];
        let p3 = pivs[i + 3];
        let p4 = pivs[i + 4];

        if !matches!(p0.kind, PivotKind::High) { continue; }
        if !matches!(p1.kind, PivotKind::Low) { continue; }
        if !matches!(p2.kind, PivotKind::High) { continue; }
        if !matches!(p3.kind, PivotKind::Low) { continue; }
        if !matches!(p4.kind, PivotKind::High) { continue; }

        // Must be reasonably recent
        if last_idx.saturating_sub(p4.idx) > 18 {
            continue;
        }

        let h1 = p0.px;
        let l1 = p1.px;
        let h2 = p2.px; // head
        let l2 = p3.px;
        let h3 = p4.px;

        // Head higher than shoulders
        if h2 < h1 + 0.50 * atr || h2 < h3 + 0.50 * atr {
            continue;
        }

        // Shoulders similar height
        if (h1 - h3).abs() > tol_shoulder {
            continue;
        }

        // Neckline (simple): average of L1 and L2
        let neck = (l1 + l2) * 0.5;

        // Require neckline break on last close
        if close > neck - 0.10 * atr {
            continue;
        }

        // Score terms
        let shoulder_sym = score::clamp01((1.0 - ((h1 - h3).abs() / tol_shoulder)) as f32);
        let head_sep = score::clamp01(((h2 - h1) / (2.0 * atr)).min(1.0) as f32);
        let break_s = score::clamp01((((neck - close) / atr) as f32) / 1.2);
        let slope_pen = score::clamp01(((ctx.slope().abs()) as f32) / 0.0012);

        let raw = weighted01(&[
            (0.35, head_sep),
            (0.25, shoulder_sym),
            (0.30, break_s),
            (0.10, 1.0 - 0.40 * slope_pen),
        ]);

        let target = neck - (h2 - neck);
        let inv = h3 + 0.70 * atr;

        let mut why = Vec::new();
        why.push(WhyPoint {
            short: "HS".to_string(),
            detail: format!(
                "H1={:.4} H2={:.4} H3={:.4} (|H1-H3|={:.4} tol={:.4})",
                h1, h2, h3, (h1 - h3).abs(), tol_shoulder
            ),
            weight: 0.16,
        });
        why.push(WhyPoint {
            short: "Neck".to_string(),
            detail: format!(
                "L1={:.4} L2={:.4} neck={:.4} close={:.4} (break_s={:.2})",
                l1, l2, neck, close, break_s
            ),
            weight: 0.14,
        });

        let mut det = Detection::from_raw(
            "Head & Shoulders",
            Bias::Bearish,
            raw,
            cal,
            Some(format!("Invalidate > {:.4}", inv)),
            Some(format!("Target ~ {:.4}", target)),
            why,
        );

        // Structured neckline segment
        let t_l1 = ctx.candles[p1.idx].ts_epoch_secs;
        let t_l2 = ctx.candles[p3.idx].ts_epoch_secs;

        det.overlays = vec![
            PatternOverlay::Segment {
                kind: PatternOverlayKind::Level,
                label: "NECK".to_string(),
                t0: t_l1,
                p0: l1,
                t1: t_l2,
                p1: l2,
            },
            PatternOverlay::HLine {
                kind: PatternOverlayKind::Level,
                label: format!("NECKAVG {:.4}", neck),
                price: neck,
            },
            PatternOverlay::HLine {
                kind: PatternOverlayKind::Invalidation,
                label: format!("INV {:.4}", inv),
                price: inv,
            },
            PatternOverlay::HLine {
                kind: PatternOverlayKind::Target,
                label: format!("TGT {:.4}", target),
                price: target,
            },
        ];

        return Some(det);
    }

    None
}

fn detect_hs_bull(
    ctx: &PatternContext,
    pivs: &[Pivot],
    close: f64,
    atr: f64,
    tol_shoulder: f64,
    cal: Calibration,
) -> Option<Detection> {
    let last_idx = ctx.candles.len().saturating_sub(1);

    // Inverse sequence: L1 H1 L2 H2 L3 (head is L2 lowest)
    for i in 0..pivs.len().saturating_sub(4) {
        let p0 = pivs[i];
        let p1 = pivs[i + 1];
        let p2 = pivs[i + 2];
        let p3 = pivs[i + 3];
        let p4 = pivs[i + 4];

        if !matches!(p0.kind, PivotKind::Low) { continue; }
        if !matches!(p1.kind, PivotKind::High) { continue; }
        if !matches!(p2.kind, PivotKind::Low) { continue; }
        if !matches!(p3.kind, PivotKind::High) { continue; }
        if !matches!(p4.kind, PivotKind::Low) { continue; }

        if last_idx.saturating_sub(p4.idx) > 18 {
            continue;
        }

        let l1 = p0.px;
        let h1 = p1.px;
        let l2 = p2.px; // head (lowest)
        let h2 = p3.px;
        let l3 = p4.px;

        // Head lower than shoulders
        if l2 > l1 - 0.50 * atr || l2 > l3 - 0.50 * atr {
            continue;
        }

        // Shoulders similar
        if (l1 - l3).abs() > tol_shoulder {
            continue;
        }

        // Neckline: average of highs
        let neck = (h1 + h2) * 0.5;

        // Require neckline break upward
        if close < neck + 0.10 * atr {
            continue;
        }

        let shoulder_sym = score::clamp01((1.0 - ((l1 - l3).abs() / tol_shoulder)) as f32);
        let head_sep = score::clamp01((((l1 - l2) / (2.0 * atr)).min(1.0)) as f32);
        let break_s = score::clamp01((((close - neck) / atr) as f32) / 1.2);
        let slope_pen = score::clamp01(((ctx.slope().abs()) as f32) / 0.0012);

        let raw = weighted01(&[
            (0.35, head_sep),
            (0.25, shoulder_sym),
            (0.30, break_s),
            (0.10, 1.0 - 0.40 * slope_pen),
        ]);

        let target = neck + (neck - l2);
        let inv = l3 - 0.70 * atr;

        let mut why = Vec::new();
        why.push(WhyPoint {
            short: "InvHS".to_string(),
            detail: format!(
                "L1={:.4} L2={:.4} L3={:.4} (|L1-L3|={:.4} tol={:.4})",
                l1, l2, l3, (l1 - l3).abs(), tol_shoulder
            ),
            weight: 0.16,
        });
        why.push(WhyPoint {
            short: "Neck".to_string(),
            detail: format!(
                "H1={:.4} H2={:.4} neck={:.4} close={:.4} (break_s={:.2})",
                h1, h2, neck, close, break_s
            ),
            weight: 0.14,
        });

        let mut det = Detection::from_raw(
            "Inverse Head & Shoulders",
            Bias::Bullish,
            raw,
            cal,
            Some(format!("Invalidate < {:.4}", inv)),
            Some(format!("Target ~ {:.4}", target)),
            why,
        );

        let t_h1 = ctx.candles[p1.idx].ts_epoch_secs;
        let t_h2 = ctx.candles[p3.idx].ts_epoch_secs;

        det.overlays = vec![
            PatternOverlay::Segment {
                kind: PatternOverlayKind::Level,
                label: "NECK".to_string(),
                t0: t_h1,
                p0: h1,
                t1: t_h2,
                p1: h2,
            },
            PatternOverlay::HLine {
                kind: PatternOverlayKind::Level,
                label: format!("NECKAVG {:.4}", neck),
                price: neck,
            },
            PatternOverlay::HLine {
                kind: PatternOverlayKind::Invalidation,
                label: format!("INV {:.4}", inv),
                price: inv,
            },
            PatternOverlay::HLine {
                kind: PatternOverlayKind::Target,
                label: format!("TGT {:.4}", target),
                price: target,
            },
        ];

        return Some(det);
    }

    None
}