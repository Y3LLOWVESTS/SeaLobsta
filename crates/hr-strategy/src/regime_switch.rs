// crates/hr-strategy/src/regime_switch.rs

use hr_core::{Bias, Regime};

use crate::intents::{StrategyIntent, StrategyIntentKind};
use crate::strategy::{Strategy, StrategyContext};

/// v0 baseline strategy:
/// Mirrors the current hr-engine decision loop behavior exactly.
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
            if p.bias == Bias::Bullish && p.confidence >= ctx.enter_conf {
                let reason = format!(
                    "[baseline] pattern={} bias={} conf={:.2} >= {:.2}",
                    p.name,
                    p.bias.label(),
                    p.confidence,
                    ctx.enter_conf
                );
                return Some(StrategyIntent {
                    kind: StrategyIntentKind::EnterLong,
                    reason,
                });
            }
            return None;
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

                return Some(StrategyIntent {
                    kind: StrategyIntentKind::ExitLong,
                    reason,
                });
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
                return None;
            }

            // Volatile => stand down on new entries.
            if matches!(regime, Some(Regime::Volatile)) {
                return None;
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

            if p.confidence >= needed {
                let r = match regime {
                    Some(r) => r.label(),
                    None => "Unknown",
                };
                let reason = format!(
                    "[regime_switch] enter: regime={} pattern={} conf={:.2} >= {:.2}",
                    r, p.name, p.confidence, needed
                );
                return Some(StrategyIntent {
                    kind: StrategyIntentKind::EnterLong,
                    reason,
                });
            }

            return None;
        }

        // -------------------------
        // EXIT (long)
        // -------------------------
        if ctx.pos_qty > 1e-9 {
            // Volatile => exit is allowed (and slightly easier).
            if matches!(regime, Some(Regime::Volatile)) {
                if p.bias == Bias::Bearish || p.confidence <= (ctx.exit_conf * 1.10) {
                    let r = regime.unwrap().label();
                    let reason = format!(
                        "[regime_switch] exit: regime={} safety (bias={} conf={:.2})",
                        r,
                        p.bias.label(),
                        p.confidence
                    );
                    return Some(StrategyIntent {
                        kind: StrategyIntentKind::ExitLong,
                        reason,
                    });
                }
                return None;
            }

            // Range: treat Double Top / Rejection High as strong exit triggers.
            if matches!(regime, Some(Regime::Ranging)) {
                if p.name == "Double Top" || p.name == "Rejection High" || p.bias == Bias::Bearish {
                    let reason = format!(
                        "[regime_switch] exit: range signal pattern={} bias={} conf={:.2}",
                        p.name,
                        p.bias.label(),
                        p.confidence
                    );
                    return Some(StrategyIntent {
                        kind: StrategyIntentKind::ExitLong,
                        reason,
                    });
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

                return Some(StrategyIntent {
                    kind: StrategyIntentKind::ExitLong,
                    reason,
                });
            }
        }

        None
    }
}