// crates/hr-strategy/src/intents.rs

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrategyIntentKind {
    EnterLong,
    ExitLong,
}

#[derive(Debug, Clone)]
pub struct StrategyIntent {
    pub kind: StrategyIntentKind,
    /// Human-readable reason (engine can wrap with "Synthetic:" or other prefixes).
    pub reason: String,
}