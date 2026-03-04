// crates/hr-risk/src/policy.rs

use crate::kill::KillDirective;
use crate::limits::{check_limits, config_from_env_once, status as limits_status};
use crate::verdict::Verdict;
use hr_core::BotState;

/// Minimal intent kind for risk evaluation (keeps hr-risk decoupled from hr-engine).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskIntentKind {
    EnterLong,
    ExitLong,
}

/// Minimal context needed to evaluate risk.
/// Engine constructs this from EngineState + pending intent.
#[derive(Debug, Clone)]
pub struct RiskContext {
    pub symbol: String,
    pub kind: RiskIntentKind,

    // universal blocks
    pub bot_state: BotState,
    pub entries_disabled: bool,

    // cooldown blocks
    pub in_cooldown: bool,
    pub cooldown_remaining_secs: u64,

    // coherence / stacking
    pub open_buy_exists: bool,
    pub open_sell_exists: bool,
    pub has_open_orders: bool,

    // exit feasibility
    pub pos_qty: f64,

    // NEW: account/limits inputs
    pub account_equity: f64,
    pub account_start_equity: f64,
    pub account_peak_equity: f64,
}

/// Evaluate risk policy. Pure function: no logging, no cooldown mutations.
/// The engine remains responsible for side effects.
///
/// v0.2 adds limits + kill-switch:
/// - if limits breached: return Verdict::kill(...) with directive
pub fn evaluate(ctx: &RiskContext) -> Verdict {
    // universal blocks
    if ctx.bot_state == BotState::Paused {
        return Verdict::reject("paused", true);
    }

    // C1: active cooldown blocks all intents (soft reject: do not set another cooldown)
    if ctx.in_cooldown {
        return Verdict::reject(
            format!(
                "cooldown active ({}s remaining)",
                ctx.cooldown_remaining_secs
            ),
            false,
        );
    }

    // ---------------------------------------------------------
    // LIMITS + KILL SWITCH (global)
    // ---------------------------------------------------------
    let cfg = config_from_env_once();
    let st = limits_status(ctx.account_equity, ctx.account_start_equity, ctx.account_peak_equity);

    if let Some(breach) = check_limits(&cfg, &st) {
        let reason = breach.reason();
        let dir = KillDirective::full_stop(cfg.kill_pause_secs, reason.clone());
        return Verdict::kill(reason, dir);
    }

    // ---------------------------------------------------------
    // Order coherence
    // ---------------------------------------------------------
    match ctx.kind {
        RiskIntentKind::EnterLong => {
            if ctx.open_sell_exists {
                return Verdict::reject(
                    "coherence: open SELL exists (cannot enter while exiting)",
                    true,
                );
            }
        }
        RiskIntentKind::ExitLong => {
            if ctx.open_buy_exists {
                return Verdict::reject(
                    "coherence: open BUY exists (wait for entry to resolve)",
                    true,
                );
            }
        }
    }

    // entry blocks
    if ctx.kind == RiskIntentKind::EnterLong {
        if ctx.entries_disabled {
            return Verdict::reject("entries disabled", true);
        }

        // prevent stacking
        if ctx.has_open_orders {
            return Verdict::reject("open order exists (no stacking)", true);
        }
    }

    // exit blocks
    if ctx.kind == RiskIntentKind::ExitLong {
        if ctx.pos_qty.abs() < 1e-9 {
            return Verdict::reject("no position to exit", true);
        }
    }

    Verdict::approve()
}