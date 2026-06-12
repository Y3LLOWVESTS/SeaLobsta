// crates/hr-engine/src/state.rs

use crate::context::{parse_timeframe_label, EngineFocus};
use hr_broker::SimOpenOrder;
use hr_core::*;
use rand::rngs::StdRng;
use rand::SeedableRng;
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentKind {
    EnterLong,
    ExitLong,
}

#[derive(Debug, Clone)]
pub struct PendingIntent {
    pub symbol: String,
    pub kind: IntentKind,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct RiskVerdict {
    pub approved: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenSides {
    pub has_buy: bool,
    pub has_sell: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TradeFrequencyProfile {
    Low,
    Medium,
    High,
}

impl TradeFrequencyProfile {
    fn from_label(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "low" | "slow" | "fees" | "fee_aware" => Some(Self::Low),
            "medium" | "med" | "normal" | "balanced" => Some(Self::Medium),
            "high" | "fast" | "throughput" | "aggressive" => Some(Self::High),
            _ => None,
        }
    }

    fn as_trade_frequency(self) -> TradeFrequency {
        match self {
            Self::Low => TradeFrequency::Low,
            Self::Medium => TradeFrequency::Medium,
            Self::High => TradeFrequency::High,
        }
    }
}

pub struct EngineState {
    pub rng: StdRng,

    pub symbols: Vec<String>,
    pub focus: EngineFocus,
    pub bot: BotStatus,

    pub start_epoch_secs: u64,
    pub tick: u64,

    /// Accelerated SIM time (epoch secs).
    pub sim_epoch_secs: u64,

    // -------------------------
    // Operator editable config
    // -------------------------
    pub decision_cfg: DecisionConfig,

    // per-symbol position (derived from fills)
    pub pos_qty: BTreeMap<String, f64>,
    pub pos_avg: BTreeMap<String, f64>,
    pub pos_mark: BTreeMap<String, f64>,

    // explainability caches
    pub last_detail: BTreeMap<String, PatternTop>,
    pub last_status: BTreeMap<String, SymbolStatus>,
    pub last_intent: BTreeMap<String, IntentStatus>,
    pub last_action: BTreeMap<String, ActionStatus>,

    // orders/fills
    pub next_order_id: OrderId,
    pub next_fill_id: FillId,
    pub open_orders: BTreeMap<String, Vec<SimOpenOrder>>,
    pub recent_fills: BTreeMap<String, VecDeque<FillView>>,

    // pipeline seam
    pub pending_intent: Option<PendingIntent>,
    pub last_risk_verdict: Option<RiskVerdict>,

    // throttles/cooldowns
    pub cooldown_until_epoch_secs: BTreeMap<String, u64>,
    pub last_intent_epoch_secs: BTreeMap<String, u64>,
    pub last_order_epoch_secs: BTreeMap<String, u64>,

    /// when we last “entered” (used for min-hold gating)
    pub last_entry_epoch_secs: BTreeMap<String, u64>,

    // account tracking (SIM)
    pub account_start_equity: f64,
    pub account_cash: f64,
    pub account_realized_pnl: f64,

    pub account_peak_equity: f64,

    pub kill_latched_until_epoch_secs: Option<u64>,
    pub kill_active: bool,
    pub kill_episode_id: u64,
    pub kill_reason: Option<String>,

    // -------------------------
    // Candle-driven SIM market
    // -------------------------
    pub market: hr_data::MarketSim,
    pub candles: hr_data::CandleCache,

    // candle-derived features
    pub features: BTreeMap<(String, Timeframe), hr_features::FeatureSet>,

    // -------------------------
    // persistence (JSONL journal)
    // -------------------------
    pub journal: Option<hr_store::JsonlJournal>,
    pub last_persisted_base_candle_ts: BTreeMap<String, u64>,

    pub last_persisted_intent_sig: BTreeMap<String, u64>,
    pub last_persisted_action_sig: BTreeMap<String, u64>,
    pub last_persisted_detail_sig: BTreeMap<String, u64>,
    pub last_persisted_status_sig: BTreeMap<String, u64>,

    pub last_persisted_decision_cfg_sig: u64,
}

impl EngineState {
    // These were legacy defaults before throttle/cooldown moved into DecisionConfig.
    // Keep for reference, but silence dead_code warnings.
    #[allow(dead_code)]
    pub const MIN_INTENT_INTERVAL_SECS: u64 = 5;
    #[allow(dead_code)]
    pub const COOLDOWN_AFTER_EXIT_SECS: u64 = 45;
    #[allow(dead_code)]
    pub const COOLDOWN_AFTER_REJECT_SECS: u64 = 8;

    pub fn new() -> Self {
        let symbols = vec![
            "BTC-USD".to_string(),
            "ETH-USD".to_string(),
            "SOL-USD".to_string(),
            "DOGE-USD".to_string(),
            "AVAX-USD".to_string(),
            "LINK-USD".to_string(),
        ];

        let default_symbol = "BTC-USD".to_string();
        let focus_symbol = std::env::var("HOODRUNNER_FOCUS_SYMBOL")
            .ok()
            .and_then(|s| {
                let s = s.trim().to_string();
                if symbols.iter().any(|x| x == &s) {
                    Some(s)
                } else {
                    None
                }
            })
            .unwrap_or(default_symbol);

        let default_tf = Timeframe::M5;
        let focus_tf = std::env::var("HOODRUNNER_FOCUS_TIMEFRAME")
            .ok()
            .and_then(|s| parse_timeframe_label(s.trim()))
            .unwrap_or(default_tf);

        let focus = EngineFocus {
            symbol: focus_symbol,
            timeframe: focus_tf,
        };

        let bot = BotStatus {
            mode: Mode::Sim,
            state: BotState::Watching,
            health: Health::Ok,
            uptime_secs: 0,
            entries_disabled: false,
            cancel_all_armed: false,
            flatten_armed: false,
            pause_until_epoch_secs: None,
            cooldown_symbol: None,
            cooldown_remaining_secs: None,
            day_pnl_abs: None,
            day_pnl_pct: None,
        };

        let start_epoch_secs = now_epoch_secs();

        let start_equity = 10_000.0;

        let base_tf = Timeframe::S15;
        let candles = hr_data::CandleCache::new(base_tf);
        let market = hr_data::MarketSim::new(base_tf, &symbols);

        let journal = std::env::var("HOODRUNNER_JOURNAL")
            .ok()
            .and_then(|p| hr_store::JsonlJournal::open(p).ok());

        let decision_cfg = decision_cfg_from_env();

        Self {
            rng: StdRng::seed_from_u64(0xC0FFEE_u64),

            symbols,
            focus,
            bot,

            start_epoch_secs,
            tick: 0,
            sim_epoch_secs: start_epoch_secs,

            decision_cfg,

            pos_qty: BTreeMap::new(),
            pos_avg: BTreeMap::new(),
            pos_mark: BTreeMap::new(),

            last_detail: BTreeMap::new(),
            last_status: BTreeMap::new(),
            last_intent: BTreeMap::new(),
            last_action: BTreeMap::new(),

            next_order_id: 1,
            next_fill_id: 1,
            open_orders: BTreeMap::new(),
            recent_fills: BTreeMap::new(),

            pending_intent: None,
            last_risk_verdict: None,

            cooldown_until_epoch_secs: BTreeMap::new(),
            last_intent_epoch_secs: BTreeMap::new(),
            last_order_epoch_secs: BTreeMap::new(),

            last_entry_epoch_secs: BTreeMap::new(),

            account_start_equity: start_equity,
            account_cash: start_equity,
            account_realized_pnl: 0.0,
            account_peak_equity: start_equity,

            kill_latched_until_epoch_secs: None,
            kill_active: false,
            kill_episode_id: 0,
            kill_reason: None,

            market,
            candles,

            features: BTreeMap::new(),

            journal,
            last_persisted_base_candle_ts: BTreeMap::new(),

            last_persisted_intent_sig: BTreeMap::new(),
            last_persisted_action_sig: BTreeMap::new(),
            last_persisted_detail_sig: BTreeMap::new(),
            last_persisted_status_sig: BTreeMap::new(),

            last_persisted_decision_cfg_sig: 0,
        }
    }

    pub fn now_epoch_secs(&self) -> u64 {
        self.sim_epoch_secs
    }

    pub fn account_equity(&self) -> f64 {
        let mut eq = self.account_cash;
        for (sym, qty) in self.pos_qty.iter() {
            let mark = *self.pos_mark.get(sym).unwrap_or(&0.0);
            eq += qty * mark;
        }
        eq
    }

    pub fn cooldown_remaining_secs(&self, sym: &str) -> u64 {
        let now = self.now_epoch_secs();
        let until = *self.cooldown_until_epoch_secs.get(sym).unwrap_or(&0);
        if until > now {
            until - now
        } else {
            0
        }
    }

    pub fn set_cooldown_secs(&mut self, sym: &str, secs: u64) {
        let now = self.now_epoch_secs();
        self.cooldown_until_epoch_secs
            .insert(sym.to_string(), now.saturating_add(secs));
    }

    pub fn min_intent_interval_remaining_secs(&self, sym: &str) -> u64 {
        let min_interval = self.decision_cfg.throttle.min_intent_interval_secs;
        if min_interval == 0 {
            return 0;
        }

        let now = self.now_epoch_secs();
        let last = *self.last_intent_epoch_secs.get(sym).unwrap_or(&0);
        if last == 0 {
            return 0;
        }

        let elapsed = now.saturating_sub(last);
        min_interval.saturating_sub(elapsed)
    }

    pub fn can_emit_new_intent(&self, sym: &str) -> bool {
        if self.cooldown_remaining_secs(sym) > 0 {
            return false;
        }

        if self.min_intent_interval_remaining_secs(sym) > 0 {
            return false;
        }

        true
    }

    pub fn note_intent_now(&mut self, sym: &str) {
        let now = self.now_epoch_secs();
        self.last_intent_epoch_secs.insert(sym.to_string(), now);
    }

    pub fn note_order_now(&mut self, sym: &str) {
        let now = self.now_epoch_secs();
        self.last_order_epoch_secs.insert(sym.to_string(), now);
    }

    pub fn open_sides(&self, sym: &str) -> OpenSides {
        let mut has_buy = false;
        let mut has_sell = false;

        if let Some(v) = self.open_orders.get(sym) {
            for o in v.iter() {
                if matches!(o.view.status, OrderStatus::Open | OrderStatus::New) {
                    match o.view.side {
                        OrderSide::Buy => has_buy = true,
                        OrderSide::Sell => has_sell = true,
                    }
                }
            }
        }

        OpenSides { has_buy, has_sell }
    }

    pub fn in_cooldown(&self, sym: &str) -> bool {
        self.cooldown_remaining_secs(sym) > 0
    }

    pub fn has_open_orders(&self, sym: &str) -> bool {
        let sides = self.open_sides(sym);
        sides.has_buy || sides.has_sell
    }

    pub fn open_order_sides(&self, sym: &str) -> OpenSides {
        self.open_sides(sym)
    }

    pub fn entries_allowed(&self) -> bool {
        !self.bot.entries_disabled && !self.kill_active && self.bot.state != BotState::Paused
    }
}

fn decision_cfg_from_env() -> DecisionConfig {
    let mut cfg = DecisionConfig::default();

    // Coarse operator-facing trade frequency profile with alias support.
    if let Some(v) = env_trade_frequency("HOODRUNNER_TRADE_FREQUENCY")
        .or_else(|| env_trade_frequency("HOODRUNNER_TRADE_PACE"))
    {
        apply_trade_frequency_profile(&mut cfg, v);
    }

    if let Some(v) = env_strategy_id("HOODRUNNER_STRATEGY") {
        cfg.strategy = v;
    }
    if let Some(v) = env_f32("HOODRUNNER_ENTER_CONF") {
        cfg.enter_conf = v;
    }
    if let Some(v) = env_f32("HOODRUNNER_EXIT_CONF") {
        cfg.exit_conf = v;
    }
    if let Some(v) = env_bool("HOODRUNNER_TRADE_ALL") {
        cfg.trade_all = v;
    }
    if let Some(v) = env_u64("HOODRUNNER_MIN_HOLD_SECS") {
        cfg.min_hold_secs = v;
    }

    if let Some(v) = env_u64("HOODRUNNER_MIN_INTENT_INTERVAL_SECS") {
        cfg.throttle.min_intent_interval_secs = v;
    }
    if let Some(v) = env_u64("HOODRUNNER_COOLDOWN_AFTER_EXIT_SECS") {
        cfg.throttle.cooldown_after_exit_secs = v;
    }
    if let Some(v) = env_u64("HOODRUNNER_COOLDOWN_AFTER_REJECT_SECS") {
        cfg.throttle.cooldown_after_reject_secs = v;
    }

    if let Some(v) = env_bool("HOODRUNNER_REQUIRE_TARGET_CONE_FOR_ENTRY") {
        cfg.require_target_cone_for_entry = v;
    }

    if let Some(v) = env_f32("HOODRUNNER_MAX_TARGET_CONE_WIDTH_RATIO") {
        cfg.max_target_cone_width_ratio = v;
    }

    // Accept both direct pct and operator-facing bps envs.
    if let Some(v) = env_f32("HOODRUNNER_MIN_TARGET_CONE_UPSIDE_PCT") {
        cfg.min_target_cone_upside_pct = v;
    }
    if let Some(v) = env_f32("HOODRUNNER_EXPECTED_PROFIT_FLOOR_BPS")
        .or_else(|| env_f32("HOODRUNNER_MIN_TARGET_CONE_UPSIDE_BPS"))
    {
        cfg.set_expected_profit_floor_bps(v);
    }

    cfg.sanitized()
}

fn apply_trade_frequency_profile(cfg: &mut DecisionConfig, profile: TradeFrequencyProfile) {
    cfg.trade_frequency = profile.as_trade_frequency();

    match profile {
        TradeFrequencyProfile::Low => {
            cfg.min_hold_secs = 30;
            cfg.throttle.min_intent_interval_secs = 5;
            cfg.throttle.cooldown_after_exit_secs = 24;
            cfg.throttle.cooldown_after_reject_secs = 8;
        }
        TradeFrequencyProfile::Medium => {
            cfg.min_hold_secs = 20;
            cfg.throttle.min_intent_interval_secs = 3;
            cfg.throttle.cooldown_after_exit_secs = 16;
            cfg.throttle.cooldown_after_reject_secs = 5;
        }
        TradeFrequencyProfile::High => {
            cfg.min_hold_secs = 15;
            cfg.throttle.min_intent_interval_secs = 1;
            cfg.throttle.cooldown_after_exit_secs = 8;
            cfg.throttle.cooldown_after_reject_secs = 2;
        }
    }
}

fn env_trade_frequency(k: &str) -> Option<TradeFrequencyProfile> {
    let v = std::env::var(k).ok()?;
    TradeFrequencyProfile::from_label(&v)
}

fn env_strategy_id(k: &str) -> Option<StrategyId> {
    let v = std::env::var(k).ok()?;
    match v.trim().to_ascii_lowercase().as_str() {
        "baseline" => Some(StrategyId::Baseline),
        "regime_switch" | "regimeswitch" => Some(StrategyId::RegimeSwitch),
        _ => None,
    }
}

fn env_f32(k: &str) -> Option<f32> {
    std::env::var(k)
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok())
}

fn env_u64(k: &str) -> Option<u64> {
    std::env::var(k)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
}

fn env_bool(k: &str) -> Option<bool> {
    std::env::var(k).ok().and_then(|s| {
        let v = s.trim().to_ascii_lowercase();
        match v.as_str() {
            "1" | "true" | "yes" | "y" | "on" => Some(true),
            "0" | "false" | "no" | "n" | "off" => Some(false),
            _ => None,
        }
    })
}

fn now_epoch_secs() -> u64 {
    wall_epoch_secs()
}

pub fn wall_epoch_secs() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}