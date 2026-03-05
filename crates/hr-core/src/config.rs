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

/// Per-symbol throttles / cooldown behavior.
/// Stored inside `DecisionConfig` so it is operator-editable + journaled + replayable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThrottleConfig {
    /// Minimum seconds between emitting intents for the same symbol.
    /// 0 disables the interval gate.
    pub min_intent_interval_secs: u64,

    /// Cooldown applied after we fully exit (sell to flat).
    /// 0 disables the post-exit cooldown.
    pub cooldown_after_exit_secs: u64,

    /// Cooldown applied after certain risk/exec rejects (when the reject says so).
    /// 0 disables the reject cooldown.
    pub cooldown_after_reject_secs: u64,
}

impl Default for ThrottleConfig {
    fn default() -> Self {
        Self {
            // More throughput than the original constants (5/45/8) but still deliberate.
            min_intent_interval_secs: 3,
            cooldown_after_exit_secs: 20,
            cooldown_after_reject_secs: 5,
        }
    }
}

impl ThrottleConfig {
    pub fn sanitized(mut self) -> Self {
        // Safety clamps (avoid absurd values from env or malformed journals)
        self.min_intent_interval_secs = self.min_intent_interval_secs.min(60);
        self.cooldown_after_exit_secs = self.cooldown_after_exit_secs.min(60 * 60);
        self.cooldown_after_reject_secs = self.cooldown_after_reject_secs.min(60 * 60);
        self
    }
}

/// Operator-editable decision knobs.
///
/// Notes:
/// - This struct is **journaled** and thus **replayable**.
/// - Add new fields carefully: always keep `#[serde(default)]` so older journals still load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecisionConfig {
    pub strategy: StrategyId,
    pub enter_conf: f32,
    pub exit_conf: f32,
    pub trade_all: bool,

    /// Minimum time to hold a position before allowing an exit intent.
    /// (applies only when pos_qty > 0)
    pub min_hold_secs: u64,

    /// Throttle/cooldown behavior (per symbol).
    pub throttle: ThrottleConfig,
}

impl Default for DecisionConfig {
    fn default() -> Self {
        Self {
            strategy: StrategyId::Baseline,

            // Default was too conservative for real pattern confidence distributions.
            // 0.52 gives you trade volume in SIM without going full "demo mode".
            enter_conf: 0.52,
            exit_conf: 0.48,

            // Keep focus-only by default. Operator can enable trade-all.
            trade_all: false,

            // Prevent instant churn.
            min_hold_secs: 20,

            throttle: ThrottleConfig::default(),
        }
    }
}

impl DecisionConfig {
    pub fn sanitized(mut self) -> Self {
        self.enter_conf = self.enter_conf.clamp(0.10, 0.98);
        self.exit_conf = self.exit_conf.clamp(0.10, 0.98);

        // Safety clamp: 0 means "no min hold"
        self.min_hold_secs = self.min_hold_secs.min(60 * 60);

        self.throttle = self.throttle.clone().sanitized();
        self
    }
}