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

/// Coarse operator-facing trade pacing.
/// This is meant to be simple and fee-aware:
/// - Low    => fewer entry opportunities, narrower symbol scan
/// - Medium => balanced default
/// - High   => fastest current behavior
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TradeFrequency {
    Low,
    Medium,
    High,
}

impl TradeFrequency {
    pub fn label(&self) -> &'static str {
        match self {
            TradeFrequency::Low => "low",
            TradeFrequency::Medium => "medium",
            TradeFrequency::High => "high",
        }
    }

    /// Flat-position entry pacing gate.
    /// 1 => every tick, 2 => every other tick, etc.
    pub fn entry_tick_stride(&self) -> u64 {
        match self {
            TradeFrequency::Low => 4,
            TradeFrequency::Medium => 2,
            TradeFrequency::High => 1,
        }
    }

    /// When trade_all is enabled, don't always scan the whole universe for fresh entries.
    /// We still allow positioned symbols to be appended by the decision loop for exits.
    pub fn max_scan_symbols_when_trade_all(&self) -> usize {
        match self {
            TradeFrequency::Low => 2,
            TradeFrequency::Medium => 3,
            TradeFrequency::High => usize::MAX,
        }
    }
}

impl Default for TradeFrequency {
    fn default() -> Self {
        TradeFrequency::Medium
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
            // Balanced default. Faster than the old legacy constants, slower than full throughput.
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
/// - This struct is journaled and thus replayable.
/// - Add new fields carefully: always keep `#[serde(default)]` so older journals still load.
/// - The operator-facing "expected profit floor" is stored internally as
///   `min_target_cone_upside_pct`.
/// - Anti-chase thresholds are now operator-editable and journaled so replay can explain them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecisionConfig {
    pub strategy: StrategyId,

    /// Coarse pacing / fee-awareness profile.
    pub trade_frequency: TradeFrequency,

    pub enter_conf: f32,
    pub exit_conf: f32,
    pub trade_all: bool,

    /// Minimum time to hold a position before allowing an exit intent.
    /// (applies only when pos_qty > 0)
    pub min_hold_secs: u64,

    /// Throttle/cooldown behavior (per symbol).
    pub throttle: ThrottleConfig,

    /// If true, fresh entries require a structured Target cone.
    /// This nudges the engine toward slower, more deliberate setups.
    pub require_target_cone_for_entry: bool,

    /// Minimum center-of-cone upside required for a long entry.
    /// Example: 0.005 => 50 bps => 0.50% projected center upside.
    pub min_target_cone_upside_pct: f32,

    /// Maximum cone width relative to center move. Smaller means tighter/more precise target range.
    /// Example: 1.25 means the projected band width may be at most 125% of the center move.
    pub max_target_cone_width_ratio: f32,

    /// Anti-chase gate:
    /// maximum allowed distance above the nearest guide line for a fresh entry.
    /// 0 disables this specific gate.
    pub max_entry_dist_above_guide_bps: f32,

    /// Anti-chase gate:
    /// minimum remaining best upside required from current mark to best target-cone edge.
    /// 0 disables this specific gate.
    pub min_remaining_best_upside_bps: f32,
}

impl Default for DecisionConfig {
    fn default() -> Self {
        Self {
            strategy: StrategyId::Baseline,
            trade_frequency: TradeFrequency::Medium,

            // Default was too conservative for real pattern confidence distributions.
            // 0.52 gives some trade volume in SIM without going full demo mode.
            enter_conf: 0.52,
            exit_conf: 0.48,

            // Keep focus-only by default. Operator can enable trade-all.
            trade_all: false,

            // Prevent instant churn.
            min_hold_secs: 20,

            throttle: ThrottleConfig::default(),

            // Keep compatibility with current behavior:
            // the profit-floor gate exists, but is opt-in unless a preset or operator enables it.
            require_target_cone_for_entry: false,

            // Operator-facing default floor: 50 bps.
            min_target_cone_upside_pct: 0.005,
            max_target_cone_width_ratio: 1.25,

            // Match the old strategy constants so old behavior is preserved by default.
            max_entry_dist_above_guide_bps: 35.0,
            min_remaining_best_upside_bps: 18.0,
        }
    }
}

impl DecisionConfig {
    pub const BPS_PER_UNIT: f32 = 10_000.0;

    /// Converts the internal pct-form threshold into operator-facing bps.
    /// Example: 0.005 -> 50.0
    pub fn expected_profit_floor_bps(&self) -> f32 {
        self.min_target_cone_upside_pct * Self::BPS_PER_UNIT
    }

    /// Sets the internal pct-form threshold from operator-facing bps.
    /// Example: 50.0 -> 0.005
    pub fn set_expected_profit_floor_bps(&mut self, bps: f32) {
        let bps = bps.clamp(0.0, Self::BPS_PER_UNIT);
        self.min_target_cone_upside_pct = bps / Self::BPS_PER_UNIT;
    }

    pub fn sanitized(mut self) -> Self {
        self.enter_conf = self.enter_conf.clamp(0.10, 0.98);
        self.exit_conf = self.exit_conf.clamp(0.10, 0.98);

        // Safety clamp: 0 means "no min hold"
        self.min_hold_secs = self.min_hold_secs.min(60 * 60);

        self.throttle = self.throttle.clone().sanitized();

        self.min_target_cone_upside_pct = self.min_target_cone_upside_pct.clamp(0.0, 1.0);
        self.max_target_cone_width_ratio = self.max_target_cone_width_ratio.clamp(0.05, 20.0);

        self.max_entry_dist_above_guide_bps =
            self.max_entry_dist_above_guide_bps.clamp(0.0, 5_000.0);
        self.min_remaining_best_upside_bps =
            self.min_remaining_best_upside_bps.clamp(0.0, 5_000.0);

        self
    }
}