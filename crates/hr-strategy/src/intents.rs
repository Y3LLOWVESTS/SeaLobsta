#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrategyIntentKind {
    EnterLong,
    ExitLong,
    /// Non-actionable decision used for operator/audit truth surfaces.
    /// This should never create a pending broker intent.
    StandDown,
}

#[derive(Debug, Clone)]
pub struct StrategyIntent {
    pub kind: StrategyIntentKind,
    /// Human-readable reason (engine can wrap with "Synthetic:" or other prefixes).
    pub reason: String,
}

impl StrategyIntent {
    pub fn enter_long(reason: impl Into<String>) -> Self {
        Self {
            kind: StrategyIntentKind::EnterLong,
            reason: reason.into(),
        }
    }

    pub fn exit_long(reason: impl Into<String>) -> Self {
        Self {
            kind: StrategyIntentKind::ExitLong,
            reason: reason.into(),
        }
    }

    pub fn stand_down(reason: impl Into<String>) -> Self {
        Self {
            kind: StrategyIntentKind::StandDown,
            reason: reason.into(),
        }
    }

    pub fn is_actionable(&self) -> bool {
        matches!(
            self.kind,
            StrategyIntentKind::EnterLong | StrategyIntentKind::ExitLong
        )
    }
}