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

    /// Thresholds (typically env-driven in engine for now).
    pub enter_conf: f32,
    pub exit_conf: f32,
}

pub trait Strategy: Send + Sync {
    fn on_tick(&self, ctx: &StrategyContext<'_>) -> Option<StrategyIntent>;
}