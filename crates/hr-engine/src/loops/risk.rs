// crates/hr-engine/src/loops/risk.rs

use crate::state::{EngineState, IntentKind, RiskVerdict};
use hr_bus::EngineEvent;
use hr_core::*;

// global limits check runs every tick (even when no pending intent)
use hr_risk::limits::{check_limits, config_from_env_once, status as limits_status};

pub fn tick(state: &mut EngineState, bus: &hr_bus::Bus) {
    // ---------------------------------------------------------
    // 1) GLOBAL LIMITS CHECK (runs every tick, independent of intents)
    // ---------------------------------------------------------
    let equity = state.account_equity();
    let start_eq = state.account_start_equity;
    let peak_eq = state.account_peak_equity;

    let cfg = config_from_env_once();
    let st = limits_status(equity, start_eq, peak_eq);

    if let Some(breach) = check_limits(&cfg, &st) {
        let reason = breach.reason();
        apply_kill(state, bus, &reason, cfg.kill_pause_secs);

        // Clear any pending intent so we don't continue trying to trade
        state.pending_intent = None;
        state.last_risk_verdict = Some(RiskVerdict {
            approved: false,
            reason,
        });
        return;
    }

    // ---------------------------------------------------------
    // 2) INTENT-SCOPED RISK EVALUATION (existing behavior)
    // ---------------------------------------------------------
    let Some(pi) = state.pending_intent.clone() else {
        state.last_risk_verdict = None;
        return;
    };

    // Map engine intent -> hr-risk intent kind
    let kind = match pi.kind {
        IntentKind::EnterLong => hr_risk::RiskIntentKind::EnterLong,
        IntentKind::ExitLong => hr_risk::RiskIntentKind::ExitLong,
    };

    // Precompute engine-derived values used by the policy
    let in_cooldown = state.in_cooldown(&pi.symbol);
    let cooldown_remaining_secs = if in_cooldown {
        state.cooldown_remaining_secs(&pi.symbol) as u64
    } else {
        0
    };

    let sides = state.open_order_sides(&pi.symbol);
    let has_open_orders = state.has_open_orders(&pi.symbol);
    let pos_qty = *state.pos_qty.get(&pi.symbol).unwrap_or(&0.0);

    // Build risk context
    let ctx = hr_risk::RiskContext {
        symbol: pi.symbol.clone(),
        kind,
        bot_state: state.bot.state,
        entries_disabled: state.bot.entries_disabled,
        in_cooldown,
        cooldown_remaining_secs,
        open_buy_exists: sides.has_buy,
        open_sell_exists: sides.has_sell,
        has_open_orders,
        pos_qty,

        // Limits inputs
        account_equity: equity,
        account_start_equity: start_eq,
        account_peak_equity: peak_eq,
    };

    // Evaluate pure risk policy
    let v = hr_risk::evaluate(&ctx);

    // (Kill should be handled by the global check now, but keep this for safety.)
    if let Some(k) = v.kill.clone() {
        apply_kill(state, bus, &k.reason, k.pause_secs);

        state.last_risk_verdict = Some(RiskVerdict {
            approved: false,
            reason: v.reason,
        });

        state.pending_intent = None;
        return;
    }

    if !v.approved {
        set_reject(state, bus, &pi.symbol, &v.reason, v.apply_reject_cooldown);
        return;
    }

    // approve
    state.last_risk_verdict = Some(RiskVerdict {
        approved: true,
        reason: v.reason,
    });
}

fn apply_kill(state: &mut EngineState, bus: &hr_bus::Bus, why: &str, pause_secs: u64) {
    let now = state.now_epoch_secs();

    // Episode latch: if kill is already active, do not re-apply or spam.
    if state.kill_active {
        return;
    }

    // If we're already paused and the pause window hasn't expired, reuse that window.
    let existing_until = state.bot.pause_until_epoch_secs;

    let until = match existing_until {
        Some(u) if now < u && state.bot.state == BotState::Paused => u,
        _ => now.saturating_add(pause_secs),
    };

    // Per-window latch (kept for compatibility; episode latch is the real behavior)
    if state.kill_latched_until_epoch_secs == Some(until) {
        return;
    }
    state.kill_latched_until_epoch_secs = Some(until);

    // Start kill episode
    state.kill_active = true;
    state.kill_episode_id = state.kill_episode_id.saturating_add(1);
    state.kill_reason = Some(why.to_string());

    // Apply operator safety side-effects
    state.bot.entries_disabled = true;
    state.bot.cancel_all_armed = true;
    state.bot.flatten_armed = true;

    // Pause the bot
    state.bot.pause_until_epoch_secs = Some(until);
    state.bot.state = BotState::Paused;

    // Narrative surface
    let sym = state.focus.symbol.clone();
    let action = ActionStatus {
        symbol: sym.clone(),
        action: "kill".to_string(),
        detail: format!(
            "KILL#{}: {why} (pause {}s)",
            state.kill_episode_id,
            until.saturating_sub(now)
        ),
    };
    state.last_action.insert(sym.clone(), action.clone());
    bus.publish_event(EngineEvent::Action(action));

    bus.publish_event(EngineEvent::Log(LogEntry {
        epoch_secs: now,
        level: LogLevel::Error,
        symbol: None,
        message: format!(
            "KILL SWITCH TRIGGERED (episode #{}): {why}. Applied: disable_entries + cancel_all(arm) + flatten(arm) + pause_until={until}",
            state.kill_episode_id,
        ),
    }));
}

fn set_reject(
    state: &mut EngineState,
    bus: &hr_bus::Bus,
    sym: &str,
    why: &str,
    apply_reject_cooldown: bool,
) {
    let detail = format!("reject: {why}");
    let action = ActionStatus {
        symbol: sym.to_string(),
        action: "reject".to_string(),
        detail: detail.clone(),
    };
    state.last_action.insert(sym.to_string(), action.clone());
    bus.publish_event(EngineEvent::Action(action));

    bus.publish_event(EngineEvent::Log(LogEntry {
        epoch_secs: state.now_epoch_secs(),
        level: LogLevel::Trace,
        symbol: Some(sym.to_string()),
        message: format!("Risk rejected: {why}"),
    }));

    state.last_risk_verdict = Some(RiskVerdict {
        approved: false,
        reason: why.to_string(),
    });

    // C1: short cooldown after rejects
    if apply_reject_cooldown {
        state.set_cooldown_secs(sym, EngineState::COOLDOWN_AFTER_REJECT_SECS);
        bus.publish_event(EngineEvent::Log(LogEntry {
            epoch_secs: state.now_epoch_secs(),
            level: LogLevel::Info,
            symbol: Some(sym.to_string()),
            message: format!(
                "Cooldown set: {sym} {}s (risk reject)",
                EngineState::COOLDOWN_AFTER_REJECT_SECS
            ),
        }));
    }

    // Clear pending intent so we don't spam the same reject forever.
    state.pending_intent = None;
}