// crates/hr-strategy/src/strategy.rs

use hr_core::{PatternTop, SymbolStatus};

use crate::intents::StrategyIntent;

#[derive(Debug, Clone)]
pub struct StrategyContext<'a> {
    pub symbol: &'a str,
    pub pos_qty: f64,

    /// Latest pattern snapshot for this symbol (if any).
    pub pattern: Option<&'a PatternTop>,

    /// Latest status snapshot (regime lives here).
    pub status: Option<&'a SymbolStatus>,

    /// Current mark / latest decision price if available.
    /// Used for late-entry / anti-chase gates.
    pub current_mark: Option<f64>,

    /// Thresholds (typically config-driven in engine).
    pub enter_conf: f32,
    pub exit_conf: f32,

    /// Optional cone-aware entry gates.
    pub require_target_cone_for_entry: bool,
    pub min_target_cone_upside_pct: f32,
    pub max_target_cone_width_ratio: f32,

    /// Anti-chase thresholds in operator-facing bps.
    /// 0 disables the specific gate.
    pub max_entry_dist_above_guide_bps: f32,
    pub min_remaining_best_upside_bps: f32,
}

pub trait Strategy: Send + Sync {
    /// Returns:
    /// - `Some(EnterLong | ExitLong)` for actionable intents
    /// - `Some(StandDown)` for operator/audit explainability
    /// - `None` when there simply isn't enough context yet (e.g. no pattern)
    fn on_tick(&self, ctx: &StrategyContext<'_>) -> Option<StrategyIntent>;
}