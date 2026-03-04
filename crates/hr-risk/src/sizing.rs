// crates/hr-risk/src/sizing.rs

use std::sync::OnceLock;

/// Position sizing policy.
///
/// Goal:
/// - Keep sizing logic inside hr-risk (policy boundary).
/// - Keep it deterministic and explainable.
/// - Wire it into exec via an optional qty override (so we can keep legacy sizing too).
///
/// Enable via env:
/// - HOODRUNNER_ATR_SIZING=1
/// Optional tuning:
/// - HOODRUNNER_RISK_PER_TRADE=0.01
/// - HOODRUNNER_STOP_ATR_MULT=2.0
/// - HOODRUNNER_MIN_STOP_PCT=0.003
/// - HOODRUNNER_MAX_POS_FRAC=0.25
#[derive(Debug, Clone)]
pub struct SizingConfig {
    /// Master enable. If false, callers should ignore sizing and use legacy qty tables.
    pub enabled: bool,

    /// Risk per trade as fraction of equity (e.g., 0.01 = 1%).
    pub risk_per_trade: f64,

    /// Estimated stop distance = stop_atr_mult * ATR_abs.
    pub stop_atr_mult: f64,

    /// Safety floor on stop distance as a percent of price (e.g., 0.003 = 0.3%).
    /// Prevents absurdly huge sizes during ultra-low ATR regimes.
    pub min_stop_pct: f64,

    /// Max position notional as fraction of equity (caps exposure even if ATR is tiny).
    pub max_pos_frac: f64,
}

impl Default for SizingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            risk_per_trade: 0.01,
            stop_atr_mult: 2.0,
            min_stop_pct: 0.003,
            max_pos_frac: 0.25,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SizingDecision {
    pub qty: f64,
    pub reason: String,
}

impl SizingDecision {
    pub fn fixed(qty: f64, reason: impl Into<String>) -> Self {
        Self {
            qty,
            reason: reason.into(),
        }
    }
}

fn env_f64(k: &str) -> Option<f64> {
    std::env::var(k).ok().and_then(|s| s.trim().parse::<f64>().ok())
}

fn env_bool(k: &str) -> Option<bool> {
    std::env::var(k).ok().map(|v| {
        let s = v.trim();
        s == "1"
            || s.eq_ignore_ascii_case("true")
            || s.eq_ignore_ascii_case("yes")
            || s.eq_ignore_ascii_case("y")
            || s.eq_ignore_ascii_case("on")
    })
}

/// Loaded once for deterministic behavior during a run.
pub fn config_from_env_once() -> &'static SizingConfig {
    static CFG: OnceLock<SizingConfig> = OnceLock::new();
    CFG.get_or_init(|| {
        let mut cfg = SizingConfig::default();

        if let Some(v) = env_bool("HOODRUNNER_ATR_SIZING") {
            cfg.enabled = v;
        }
        if let Some(v) = env_f64("HOODRUNNER_RISK_PER_TRADE") {
            cfg.risk_per_trade = v;
        }
        if let Some(v) = env_f64("HOODRUNNER_STOP_ATR_MULT") {
            cfg.stop_atr_mult = v;
        }
        if let Some(v) = env_f64("HOODRUNNER_MIN_STOP_PCT") {
            cfg.min_stop_pct = v;
        }
        if let Some(v) = env_f64("HOODRUNNER_MAX_POS_FRAC") {
            cfg.max_pos_frac = v;
        }

        // sanitize
        if !cfg.risk_per_trade.is_finite() || cfg.risk_per_trade <= 0.0 {
            cfg.risk_per_trade = 0.01;
        }
        cfg.risk_per_trade = cfg.risk_per_trade.clamp(0.0001, 0.25);

        if !cfg.stop_atr_mult.is_finite() || cfg.stop_atr_mult <= 0.0 {
            cfg.stop_atr_mult = 2.0;
        }
        cfg.stop_atr_mult = cfg.stop_atr_mult.clamp(0.25, 10.0);

        if !cfg.min_stop_pct.is_finite() || cfg.min_stop_pct <= 0.0 {
            cfg.min_stop_pct = 0.003;
        }
        cfg.min_stop_pct = cfg.min_stop_pct.clamp(0.0001, 0.20);

        if !cfg.max_pos_frac.is_finite() || cfg.max_pos_frac <= 0.0 {
            cfg.max_pos_frac = 0.25;
        }
        cfg.max_pos_frac = cfg.max_pos_frac.clamp(0.01, 2.0);

        cfg
    })
}

/// ATR-based sizing.
///
/// Inputs:
/// - equity: current account equity (cash + mark-to-market)
/// - mark: current mark price
/// - atr_abs: ATR in *price units* (not percent)
///
/// Output:
/// - qty sized so that (stop_distance * qty) ~= equity * risk_per_trade,
///   capped by max_pos_frac exposure.
pub fn decide_entry_qty_atr(
    cfg: &SizingConfig,
    equity: f64,
    mark: f64,
    atr_abs: f64,
) -> Option<SizingDecision> {
    if !cfg.enabled {
        return None;
    }
    if !equity.is_finite() || equity <= 0.0 {
        return None;
    }
    if !mark.is_finite() || mark <= 0.0 {
        return None;
    }
    if !atr_abs.is_finite() || atr_abs <= 0.0 {
        return None;
    }

    let risk_usd = (equity * cfg.risk_per_trade).max(0.0);
    if risk_usd <= 0.0 {
        return None;
    }

    // stop distance: ATR-based, but never below a small % of price
    let stop_from_atr = cfg.stop_atr_mult * atr_abs;
    let stop_from_pct = cfg.min_stop_pct * mark;
    let stop_dist = stop_from_atr.max(stop_from_pct).max(1e-12);

    let mut qty = risk_usd / stop_dist;

    // exposure cap (max notional fraction of equity)
    let max_notional = (cfg.max_pos_frac * equity).max(0.0);
    if max_notional > 0.0 {
        let qty_cap = max_notional / mark;
        if qty_cap.is_finite() && qty_cap > 0.0 {
            qty = qty.min(qty_cap);
        }
    }

    if !qty.is_finite() || qty <= 0.0 {
        return None;
    }

    Some(SizingDecision {
        qty,
        reason: format!(
            "atr_sizing: eq={:.2} risk={:.4} stop_dist={:.6} (atr_abs={:.6}, stop_atr_mult={:.2}, min_stop_pct={:.4}) max_pos_frac={:.2}",
            equity,
            cfg.risk_per_trade,
            stop_dist,
            atr_abs,
            cfg.stop_atr_mult,
            cfg.min_stop_pct,
            cfg.max_pos_frac
        ),
    })
}