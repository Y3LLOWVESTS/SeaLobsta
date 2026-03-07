// crates/hr-engine/src/loops/decision.rs

use crate::state::{EngineState, IntentKind, PendingIntent};
use hr_bus::EngineEvent;
use hr_core::*;
use hr_strategy::{
    BaselineStrategy, RegimeSwitchStrategy, Strategy, StrategyContext, StrategyIntentKind,
};
use std::sync::OnceLock;

/// Decision = “what we want to do” (no broker actions here).
///
/// Truth source:
/// - state.decision_cfg (editable by operator; journaled; replayable)
pub fn tick(state: &mut EngineState, bus: &hr_bus::Bus) {
    // no decisions while paused
    if state.bot.state == BotState::Paused {
        return;
    }

    // If an intent is already pending, don't create a new one this tick
    if state.pending_intent.is_some() {
        return;
    }

    let cfg = state.decision_cfg.clone();
    let trade_all = cfg.trade_all;

    // Build a candidate scan list.
    let mut syms: Vec<String> = if trade_all {
        state.symbols.clone()
    } else {
        vec![state.focus.symbol.clone()]
    };

    if syms.is_empty() {
        return;
    }

    if trade_all && syms.len() > 1 {
        let start = (state.tick as usize) % syms.len();
        syms.rotate_left(start);
    }

    let strat: &dyn Strategy = match cfg.strategy {
        StrategyId::Baseline => baseline(),
        StrategyId::RegimeSwitch => regime_switch(),
    };

    for sym in syms {
        // cooldown / min interval is per-symbol
        if !state.can_emit_new_intent(&sym) {
            continue;
        }

        // Early no-stacking gate:
        // do not even generate a new intent while an order is still working.
        // This reduces intent->risk/exec reject churn and makes A/B runs cleaner.
        if state.has_open_orders(&sym) {
            continue;
        }

        let qty = *state.pos_qty.get(&sym).unwrap_or(&0.0);

        // Need pattern context (borrow, don't clone)
        let Some(p) = state.last_detail.get(&sym) else {
            continue;
        };

        // Optional: regime/status truth surface
        let status = state.last_status.get(&sym);

        let ctx = StrategyContext {
            symbol: &sym,
            pos_qty: qty,
            pattern: Some(p),
            status,
            enter_conf: cfg.enter_conf,
            exit_conf: cfg.exit_conf,
        };

        let Some(si) = strat.on_tick(&ctx) else {
            continue;
        };

        let (intent_str, pending_kind) = match si.kind {
            StrategyIntentKind::EnterLong => ("enter", IntentKind::EnterLong),
            StrategyIntentKind::ExitLong => ("exit", IntentKind::ExitLong),
        };

        // Early entry suppression:
        // if operator disabled entries (or kill is active), do not even emit an Enter intent.
        if pending_kind == IntentKind::EnterLong && !state.entries_allowed() {
            continue;
        }

        // Min-hold gate (only blocks exits while position is open)
        if pending_kind == IntentKind::ExitLong && qty > 1e-9 && cfg.min_hold_secs > 0 {
            let now = state.now_epoch_secs();
            let entry_ts = *state.last_entry_epoch_secs.get(&sym).unwrap_or(&0);
            if entry_ts > 0 {
                let held = now.saturating_sub(entry_ts);
                if held < cfg.min_hold_secs {
                    let rem = cfg.min_hold_secs - held;
                    bus.publish_event(EngineEvent::Log(LogEntry {
                        epoch_secs: now,
                        level: LogLevel::Trace,
                        symbol: Some(sym.clone()),
                        message: format!("Exit blocked by min_hold: {rem}s remaining"),
                    }));
                    continue;
                }
            }
        }

        let intent = IntentStatus {
            symbol: sym.clone(),
            intent: intent_str.to_string(),
            reason: format!("Synthetic: {}", si.reason),
            pattern_name: Some(p.name.clone()),
            pattern_timeframe: Some(p.timeframe),
            pattern_bias: Some(p.bias),
            pattern_confidence: Some(p.confidence),
        };

        state.last_intent.insert(sym.clone(), intent.clone());
        bus.publish_event(EngineEvent::Intent(intent));

        state.pending_intent = Some(PendingIntent {
            symbol: sym.clone(),
            kind: pending_kind,
            reason: si.reason,
        });

        state.note_intent_now(&sym);
        return; // only one intent per tick
    }
}

fn baseline() -> &'static BaselineStrategy {
    static S: OnceLock<BaselineStrategy> = OnceLock::new();
    S.get_or_init(BaselineStrategy::new)
}

fn regime_switch() -> &'static RegimeSwitchStrategy {
    static S: OnceLock<RegimeSwitchStrategy> = OnceLock::new();
    S.get_or_init(RegimeSwitchStrategy::new)
}