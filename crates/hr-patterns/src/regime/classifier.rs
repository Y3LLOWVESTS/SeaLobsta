// crates/hr-patterns/src/regime/classifier.rs

use crate::context::PatternContext;
use crate::score;
use hr_core::{Regime, WhyPoint};

/// Classify regime from features (matches current engine heuristic thresholds).
pub fn classify(ctx: &PatternContext) -> (Regime, Vec<WhyPoint>) {
    let slope = ctx.fs.ema_slope_norm;
    let atr_pct = ctx.fs.atr_pct;

    // same thresholds as engine loop's derive_pattern
    let volatile = atr_pct > 0.012;
    let trend_up = slope > 0.00055;
    let trend_dn = slope < -0.00055;

    let regime = if volatile {
        Regime::Volatile
    } else if trend_up {
        Regime::TrendingUp
    } else if trend_dn {
        Regime::TrendingDown
    } else {
        Regime::Ranging
    };

    // Why trace
    let mut why = Vec::new();
    why.push(WhyPoint {
        short: "Regime".to_string(),
        detail: format!(
            "{} (slope={:.6}, atr_pct={:.4})",
            regime.label(),
            slope,
            atr_pct
        ),
        weight: 0.20,
    });

    // Small signal breakdown so operators see the contributors
    let slope_s = score::clamp01((slope.abs() as f32) / 0.0012);
    let vol_s = score::clamp01(((atr_pct as f32) / 0.02).min(1.0));

    why.push(WhyPoint {
        short: "Slope".to_string(),
        detail: format!("trend strength {:.2}/1.0", slope_s),
        weight: 0.10,
    });
    why.push(WhyPoint {
        short: "Vol".to_string(),
        detail: format!("volatility {:.2}/1.0", vol_s),
        weight: 0.10,
    });

    (regime, why)
}