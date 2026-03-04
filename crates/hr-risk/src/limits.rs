// crates/hr-risk/src/limits.rs

use std::sync::OnceLock;

/// Risk limits configuration.
///
/// Notes:
/// - We keep defaults conservative for SIM.
/// - Values can be overridden with env vars (loaded once).
#[derive(Debug, Clone)]
pub struct LimitsConfig {
    /// Max loss for the session/day in dollars (equity drop from start).
    pub max_daily_loss_abs: f64,

    /// Max drawdown from peak equity in dollars.
    pub max_drawdown_abs: f64,

    /// Optional percent caps (0 disables).
    pub max_daily_loss_pct: f64,
    pub max_drawdown_pct: f64,

    /// When breached, how long to pause (seconds). Default 15 minutes.
    pub kill_pause_secs: u64,

    /// NEW: deterministic test switch.
    /// If true, limits will breach immediately with reason "forced kill".
    pub force_kill: bool,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_daily_loss_abs: 250.0,
            max_drawdown_abs: 350.0,
            max_daily_loss_pct: 0.0,
            max_drawdown_pct: 0.0,
            kill_pause_secs: 15 * 60,
            force_kill: false,
        }
    }
}

/// What limit tripped (structured).
#[derive(Debug, Clone)]
pub enum LimitsBreach {
    ForcedKill,

    DailyLossAbs { loss_abs: f64, cap_abs: f64 },
    DailyLossPct { loss_pct: f64, cap_pct: f64 },
    DrawdownAbs { dd_abs: f64, cap_abs: f64 },
    DrawdownPct { dd_pct: f64, cap_pct: f64 },
}

impl LimitsBreach {
    pub fn short(&self) -> &'static str {
        match self {
            LimitsBreach::ForcedKill => "forced kill",
            LimitsBreach::DailyLossAbs { .. } => "daily loss ($)",
            LimitsBreach::DailyLossPct { .. } => "daily loss (%)",
            LimitsBreach::DrawdownAbs { .. } => "drawdown ($)",
            LimitsBreach::DrawdownPct { .. } => "drawdown (%)",
        }
    }

    pub fn reason(&self) -> String {
        match self {
            LimitsBreach::ForcedKill => "limit: forced kill (HOODRUNNER_FORCE_KILL=1)".to_string(),
            LimitsBreach::DailyLossAbs { loss_abs, cap_abs } => {
                format!("limit: daily loss ${:.2} > ${:.2}", loss_abs, cap_abs)
            }
            LimitsBreach::DailyLossPct { loss_pct, cap_pct } => {
                format!("limit: daily loss {:.2}% > {:.2}%", loss_pct, cap_pct)
            }
            LimitsBreach::DrawdownAbs { dd_abs, cap_abs } => {
                format!("limit: drawdown ${:.2} > ${:.2}", dd_abs, cap_abs)
            }
            LimitsBreach::DrawdownPct { dd_pct, cap_pct } => {
                format!("limit: drawdown {:.2}% > {:.2}%", dd_pct, cap_pct)
            }
        }
    }
}

/// Computed status snapshot (useful for UI later).
#[derive(Debug, Clone)]
pub struct LimitsStatus {
    pub equity: f64,
    pub start_equity: f64,
    pub peak_equity: f64,
    pub daily_pnl_abs: f64,
    pub daily_pnl_pct: f64,
    pub drawdown_abs: f64,
    pub drawdown_pct: f64,
}

/// Build a status snapshot from basic equity numbers.
pub fn status(equity: f64, start_equity: f64, peak_equity: f64) -> LimitsStatus {
    let daily_pnl_abs = equity - start_equity;
    let daily_pnl_pct = if start_equity.abs() < 1e-9 {
        0.0
    } else {
        (daily_pnl_abs / start_equity) * 100.0
    };

    let drawdown_abs = (peak_equity - equity).max(0.0);
    let drawdown_pct = if peak_equity.abs() < 1e-9 {
        0.0
    } else {
        (drawdown_abs / peak_equity) * 100.0
    };

    LimitsStatus {
        equity,
        start_equity,
        peak_equity,
        daily_pnl_abs,
        daily_pnl_pct,
        drawdown_abs,
        drawdown_pct,
    }
}

/// Check limits; returns first breach if any.
pub fn check_limits(cfg: &LimitsConfig, st: &LimitsStatus) -> Option<LimitsBreach> {
    // NEW: deterministic test switch
    if cfg.force_kill {
        return Some(LimitsBreach::ForcedKill);
    }

    // Daily loss (abs)
    let loss_abs = (-st.daily_pnl_abs).max(0.0);
    if cfg.max_daily_loss_abs > 0.0 && loss_abs > cfg.max_daily_loss_abs {
        return Some(LimitsBreach::DailyLossAbs {
            loss_abs,
            cap_abs: cfg.max_daily_loss_abs,
        });
    }

    // Daily loss (%)
    let loss_pct = (-st.daily_pnl_pct).max(0.0);
    if cfg.max_daily_loss_pct > 0.0 && loss_pct > cfg.max_daily_loss_pct {
        return Some(LimitsBreach::DailyLossPct {
            loss_pct,
            cap_pct: cfg.max_daily_loss_pct,
        });
    }

    // Drawdown (abs)
    if cfg.max_drawdown_abs > 0.0 && st.drawdown_abs > cfg.max_drawdown_abs {
        return Some(LimitsBreach::DrawdownAbs {
            dd_abs: st.drawdown_abs,
            cap_abs: cfg.max_drawdown_abs,
        });
    }

    // Drawdown (%)
    if cfg.max_drawdown_pct > 0.0 && st.drawdown_pct > cfg.max_drawdown_pct {
        return Some(LimitsBreach::DrawdownPct {
            dd_pct: st.drawdown_pct,
            cap_pct: cfg.max_drawdown_pct,
        });
    }

    None
}

/// Read limits config from env once.
pub fn config_from_env_once() -> LimitsConfig {
    static CACHED: OnceLock<LimitsConfig> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let mut c = LimitsConfig::default();

            if let Some(v) = env_f64("HOODRUNNER_MAX_DAILY_LOSS_ABS") {
                c.max_daily_loss_abs = v.max(0.0);
            }
            if let Some(v) = env_f64("HOODRUNNER_MAX_DRAWDOWN_ABS") {
                c.max_drawdown_abs = v.max(0.0);
            }
            if let Some(v) = env_f64("HOODRUNNER_MAX_DAILY_LOSS_PCT") {
                c.max_daily_loss_pct = v.max(0.0);
            }
            if let Some(v) = env_f64("HOODRUNNER_MAX_DRAWDOWN_PCT") {
                c.max_drawdown_pct = v.max(0.0);
            }
            if let Some(v) = env_u64("HOODRUNNER_KILL_PAUSE_SECS") {
                c.kill_pause_secs = v;
            }

            // NEW: deterministic test switch
            c.force_kill = env_bool("HOODRUNNER_FORCE_KILL").unwrap_or(false);

            c
        })
        .clone()
}

fn env_f64(k: &str) -> Option<f64> {
    std::env::var(k).ok().and_then(|s| s.trim().parse::<f64>().ok())
}

fn env_u64(k: &str) -> Option<u64> {
    std::env::var(k).ok().and_then(|s| s.trim().parse::<u64>().ok())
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