// crates/hr-core/src/config.rs

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrategyId {
    Baseline,
    RegimeSwitch,
}

impl StrategyId {
    pub fn label(&self) -> &'static str {
        match self {
            StrategyId::Baseline => "baseline",
            StrategyId::RegimeSwitch => "regime_switch",
        }
    }
}

impl Default for StrategyId {
    fn default() -> Self {
        StrategyId::Baseline
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionConfig {
    pub strategy: StrategyId,
    pub enter_conf: f32,
    pub exit_conf: f32,
    pub trade_all: bool,

    /// Minimum time to hold a position before allowing an exit intent.
    /// (applies only when pos_qty > 0)
    #[serde(default)]
    pub min_hold_secs: u64,
}

impl Default for DecisionConfig {
    fn default() -> Self {
        Self {
            strategy: StrategyId::Baseline,
            enter_conf: 0.62,
            exit_conf: 0.48,
            trade_all: false,
            min_hold_secs: 20,
        }
    }
}

impl DecisionConfig {
    pub fn sanitized(mut self) -> Self {
        self.enter_conf = self.enter_conf.clamp(0.10, 0.98);
        self.exit_conf = self.exit_conf.clamp(0.10, 0.98);

        // Safety clamp: 0 means "no min hold"
        self.min_hold_secs = self.min_hold_secs.min(60 * 60);
        self
    }
}