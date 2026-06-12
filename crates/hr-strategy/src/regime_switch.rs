// crates/hr-strategy/src/regime_switch.rs

use hr_core::{Bias, PatternOverlayKind, PatternTop, Regime};
use std::cmp::Ordering;

use crate::intents::StrategyIntent;
use crate::strategy::{Strategy, StrategyContext};

#[derive(Debug, Clone, Copy)]
struct ConeStats {
    center_upside_pct: f32,
    best_upside_pct: f32,
    width_ratio: f32,
}

fn bps_to_pct(bps: f32) -> f32 {
    bps / 10_000.0
}

fn pct_to_bps(pct_unit: f32) -> f32 {
    pct_unit * 10_000.0
}

fn read_cone_stats(p: &PatternTop) -> Option<ConeStats> {
    Some(ConeStats {
        center_upside_pct: p.target_cone_center_upside_pct()? as f32,
        best_upside_pct: p.target_cone_best_upside_pct()? as f32,
        width_ratio: p.target_cone_width_ratio()? as f32,
    })
}

fn evaluate_entry_cone(
    ctx: &StrategyContext<'_>,
    p: &PatternTop,
) -> Result<Option<ConeStats>, String> {
    let stats = read_cone_stats(p);

    if stats.is_none() {
        if ctx.require_target_cone_for_entry {
            return Err("missing target cone (profit-floor gate enabled)".to_string());
        }
        return Ok(None);
    }

    let stats = stats.unwrap();

    if stats.center_upside_pct < ctx.min_target_cone_upside_pct {
        return Err(format!(
            "cone center upside {:.2}% ({:.0} bps) < floor {:.2}% ({:.0} bps)",
            stats.center_upside_pct * 100.0,
            pct_to_bps(stats.center_upside_pct),
            ctx.min_target_cone_upside_pct * 100.0,
            pct_to_bps(ctx.min_target_cone_upside_pct)
        ));
    }

    if stats.width_ratio > ctx.max_target_cone_width_ratio {
        return Err(format!(
            "cone width ratio {:.2} > {:.2}",
            stats.width_ratio, ctx.max_target_cone_width_ratio
        ));
    }

    Ok(Some(stats))
}

fn cone_note(stats: Option<ConeStats>) -> String {
    match stats {
        Some(s) => format!(
            " cone(center={:.2}%/{:.0}bps best={:.2}%/{:.0}bps width={:.2})",
            s.center_upside_pct * 100.0,
            pct_to_bps(s.center_upside_pct),
            s.best_upside_pct * 100.0,
            pct_to_bps(s.best_upside_pct),
            s.width_ratio
        ),
        None => String::new(),
    }
}

fn anti_chase_note(ctx: &StrategyContext<'_>) -> String {
    let mut parts: Vec<String> = Vec::new();

    if ctx.max_entry_dist_above_guide_bps > 0.0 {
        parts.push(format!(
            "guide<={:.0}bps",
            ctx.max_entry_dist_above_guide_bps
        ));
    }

    if ctx.min_remaining_best_upside_bps > 0.0 {
        parts.push(format!(
            "remain>={:.0}bps",
            ctx.min_remaining_best_upside_bps
        ));
    }

    if parts.is_empty() {
        String::new()
    } else {
        format!(" anti_chase({})", parts.join(" "))
    }
}

fn regime_label(regime: Option<Regime>) -> &'static str {
    match regime {
        Some(r) => r.label(),
        None => "Unknown",
    }
}

fn nearest_guide_price(p: &PatternTop, mark: f64) -> Option<f64> {
    p.overlays
        .iter()
        .filter(|ov| matches!(ov.kind(), PatternOverlayKind::Guide))
        .map(|ov| ov.rep_price())
        .filter(|px| px.is_finite() && *px > 1e-9)
        .min_by(|a, b| {
            let da = (*a - mark).abs();
            let db = (*b - mark).abs();
            da.partial_cmp(&db).unwrap_or(Ordering::Equal)
        })
}

fn remaining_best_upside_pct(p: &PatternTop, mark: f64) -> Option<f32> {
    let (_, lo1, hi1) = p.target_cone()?;
    let base = mark.abs().max(1e-9);
    let best = lo1.max(hi1);
    Some(((best - mark) / base) as f32)
}

fn evaluate_anti_chase(ctx: &StrategyContext<'_>, p: &PatternTop) -> Result<(), String> {
    let Some(mark) = ctx.current_mark.filter(|m| m.is_finite() && *m > 1e-9) else {
        return Ok(());
    };

    if ctx.max_entry_dist_above_guide_bps > 0.0 {
        if let Some(guide_px) = nearest_guide_price(p, mark) {
            let dist_pct = ((mark - guide_px) / guide_px.abs().max(1e-9)) as f32;
            if dist_pct > bps_to_pct(ctx.max_entry_dist_above_guide_bps) {
                return Err(format!(
                    "anti-chase: mark {:.4} is {:.0} bps above guide {:.4} > {:.0} bps cap",
                    mark,
                    pct_to_bps(dist_pct.max(0.0)),
                    guide_px,
                    ctx.max_entry_dist_above_guide_bps
                ));
            }
        }
    }

    if ctx.min_remaining_best_upside_bps > 0.0 {
        if let Some(rem_best_pct) = remaining_best_upside_pct(p, mark) {
            if rem_best_pct < bps_to_pct(ctx.min_remaining_best_upside_bps) {
                return Err(format!(
                    "anti-chase: remaining best upside {:.2}% ({:.0} bps) < {:.2}% ({:.0} bps)",
                    rem_best_pct * 100.0,
                    pct_to_bps(rem_best_pct),
                    bps_to_pct(ctx.min_remaining_best_upside_bps) * 100.0,
                    ctx.min_remaining_best_upside_bps
                ));
            }
        }
    }

    Ok(())
}

/// v0 baseline strategy:
/// Mirrors the current hr-engine decision loop behavior, but can optionally
/// require a structured target cone for fresh entries.
#[derive(Debug, Default)]
pub struct BaselineStrategy;

impl BaselineStrategy {
    pub fn new() -> Self {
        Self
    }
}

impl Strategy for BaselineStrategy {
    fn on_tick(&self, ctx: &StrategyContext<'_>) -> Option<StrategyIntent> {
        let p = ctx.pattern?;

        // ENTER: flat, bullish enough
        if ctx.pos_qty.abs() < 1e-9 {
            if p.bias != Bias::Bullish {
                return Some(StrategyIntent::stand_down(format!(
                    "[baseline] stand_down: pattern={} bias={} (need Bullish)",
                    p.name,
                    p.bias.label(),
                )));
            }

            if p.confidence < ctx.enter_conf {
                return Some(StrategyIntent::stand_down(format!(
                    "[baseline] stand_down: pattern={} conf={:.2} < {:.2}",
                    p.name, p.confidence, ctx.enter_conf
                )));
            }

            let cone_stats = match evaluate_entry_cone(ctx, p) {
                Ok(v) => v,
                Err(reason) => {
                    return Some(StrategyIntent::stand_down(format!(
                        "[baseline] stand_down: pattern={} {}",
                        p.name, reason
                    )));
                }
            };

            if let Err(reason) = evaluate_anti_chase(ctx, p) {
                return Some(StrategyIntent::stand_down(format!(
                    "[baseline] stand_down: pattern={} {}",
                    p.name, reason
                )));
            }

            let reason = format!(
                "[baseline] pattern={} bias={} conf={:.2} >= {:.2}{}{}",
                p.name,
                p.bias.label(),
                p.confidence,
                ctx.enter_conf,
                cone_note(cone_stats),
                anti_chase_note(ctx),
            );
            return Some(StrategyIntent::enter_long(reason));
        }

        // EXIT: long, bias flips bearish OR confidence collapses
        if ctx.pos_qty > 1e-9 {
            let should_exit = (p.bias == Bias::Bearish) || (p.confidence <= ctx.exit_conf);
            if should_exit {
                let reason = if p.bias == Bias::Bearish {
                    format!(
                        "[baseline] pattern={} bias={} (flip) conf={:.2}",
                        p.name,
                        p.bias.label(),
                        p.confidence
                    )
                } else {
                    format!(
                        "[baseline] pattern={} conf={:.2} <= {:.2}",
                        p.name, p.confidence, ctx.exit_conf
                    )
                };

                return Some(StrategyIntent::exit_long(reason));
            }
        }

        None
    }
}

/// RegimeSwitchStrategy:
/// - Trend: prefer continuation / breakout-retest style entries (higher bar)
/// - Range: prefer double-bottom / rejection-low entries (slightly lower bar)
/// - Volatile: stand down (no new entries), exits are allowed
#[derive(Debug, Default)]
pub struct RegimeSwitchStrategy;

impl RegimeSwitchStrategy {
    pub fn new() -> Self {
        Self
    }
}

impl Strategy for RegimeSwitchStrategy {
    fn on_tick(&self, ctx: &StrategyContext<'_>) -> Option<StrategyIntent> {
        let p = ctx.pattern?;

        // If we don't know regime, behave like baseline (safe fallback).
        let regime = ctx.status.map(|s| s.regime);

        // -------------------------
        // ENTER (flat)
        // -------------------------
        if ctx.pos_qty.abs() < 1e-9 {
            // Never enter on bearish/neutral bias in v0.1.
            if p.bias != Bias::Bullish {
                return Some(StrategyIntent::stand_down(format!(
                    "[regime_switch] stand_down: regime={} pattern={} bias={} (need Bullish)",
                    regime_label(regime),
                    p.name,
                    p.bias.label(),
                )));
            }

            // Volatile => stand down on new entries.
            if matches!(regime, Some(Regime::Volatile)) {
                return Some(StrategyIntent::stand_down(format!(
                    "[regime_switch] stand_down: regime={} pattern={} new entries disabled in volatile regime",
                    regime_label(regime),
                    p.name,
                )));
            }

            // Pattern-aware thresholds:
            // - Range: allow slightly lower confidence for "range rejection" patterns.
            // - Trend: require normal threshold (or slightly higher for weaker labels).
            let mut needed = ctx.enter_conf;

            if matches!(regime, Some(Regime::Ranging)) {
                if p.name == "Double Bottom" || p.name == "Rejection Low" {
                    needed = (ctx.enter_conf * 0.75).clamp(0.10, 0.98);
                }
            }

            if matches!(regime, Some(Regime::TrendingUp)) {
                if p.name == "Trend Continuation" {
                    needed = (ctx.enter_conf * 1.05).clamp(0.10, 0.98);
                }
            }

            if p.confidence < needed {
                return Some(StrategyIntent::stand_down(format!(
                    "[regime_switch] stand_down: regime={} pattern={} conf={:.2} < {:.2}",
                    regime_label(regime),
                    p.name,
                    p.confidence,
                    needed
                )));
            }

            let cone_stats = match evaluate_entry_cone(ctx, p) {
                Ok(v) => v,
                Err(reason) => {
                    return Some(StrategyIntent::stand_down(format!(
                        "[regime_switch] stand_down: regime={} pattern={} {}",
                        regime_label(regime),
                        p.name,
                        reason
                    )));
                }
            };

            if let Err(reason) = evaluate_anti_chase(ctx, p) {
                return Some(StrategyIntent::stand_down(format!(
                    "[regime_switch] stand_down: regime={} pattern={} {}",
                    regime_label(regime),
                    p.name,
                    reason
                )));
            }

            let reason = format!(
                "[regime_switch] enter: regime={} pattern={} conf={:.2} >= {:.2}{}{}",
                regime_label(regime),
                p.name,
                p.confidence,
                needed,
                cone_note(cone_stats),
                anti_chase_note(ctx),
            );
            return Some(StrategyIntent::enter_long(reason));
        }

        // -------------------------
        // EXIT (long)
        // -------------------------
        if ctx.pos_qty > 1e-9 {
            // Volatile => exit is allowed (and slightly easier).
            if matches!(regime, Some(Regime::Volatile)) {
                if p.bias == Bias::Bearish || p.confidence <= (ctx.exit_conf * 1.10) {
                    let reason = format!(
                        "[regime_switch] exit: regime={} safety (bias={} conf={:.2})",
                        regime.unwrap().label(),
                        p.bias.label(),
                        p.confidence
                    );
                    return Some(StrategyIntent::exit_long(reason));
                }
                return None;
            }

            // Range: treat Double Top / Rejection High as strong exit triggers.
            if matches!(regime, Some(Regime::Ranging)) {
                if p.name == "Double Top" || p.name == "Rejection High" || p.bias == Bias::Bearish
                {
                    let reason = format!(
                        "[regime_switch] exit: range signal pattern={} bias={} conf={:.2}",
                        p.name,
                        p.bias.label(),
                        p.confidence
                    );
                    return Some(StrategyIntent::exit_long(reason));
                }
            }

            // General exit rules (baseline-compatible):
            if p.bias == Bias::Bearish || p.confidence <= ctx.exit_conf {
                let reason = if p.bias == Bias::Bearish {
                    format!(
                        "[regime_switch] exit: pattern={} bias={} (flip) conf={:.2}",
                        p.name,
                        p.bias.label(),
                        p.confidence
                    )
                } else {
                    format!(
                        "[regime_switch] exit: pattern={} conf={:.2} <= {:.2}",
                        p.name, p.confidence, ctx.exit_conf
                    )
                };

                return Some(StrategyIntent::exit_long(reason));
            }
        }

        None
    }
}