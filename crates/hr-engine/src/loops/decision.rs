// crates/hr-engine/src/loops/decision.rs

use crate::state::{EngineState, IntentKind, PendingIntent};
use hr_bus::EngineEvent;
use hr_core::*;
use hr_strategy::{
    BaselineStrategy, RegimeSwitchStrategy, Strategy, StrategyContext, StrategyIntentKind,
};
use std::collections::BTreeSet;
use std::sync::OnceLock;

const OPEN_POS_EPS: f64 = 1e-9;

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
    let syms = build_scan_list(state, trade_all, cfg.trade_frequency);
    if syms.is_empty() {
        return;
    }

    let strat: &dyn Strategy = match cfg.strategy {
        StrategyId::Baseline => baseline(),
        StrategyId::RegimeSwitch => regime_switch(),
    };

    for sym in syms {
        let qty = *state.pos_qty.get(&sym).unwrap_or(&0.0);
        let has_position = qty.abs() > OPEN_POS_EPS;

        // cooldown / min interval is per-symbol
        if !state.can_emit_new_intent(&sym) {
            let cooldown_remaining = state.cooldown_remaining_secs(&sym);
            let why = if cooldown_remaining > 0 {
                format!(
                    "[decision] stand_down: cooldown active ({}s remaining)",
                    cooldown_remaining
                )
            } else {
                "[decision] stand_down: min intent interval active".to_string()
            };

            let detail = state.last_detail.get(&sym).cloned();
            publish_symbol_stand_down(state, bus, &sym, why, detail.as_ref());
            continue;
        }

        // Early no-stacking gate:
        // do not even generate a new intent while an order is still working.
        // This reduces intent->risk/exec reject churn and makes A/B runs cleaner.
        if state.has_open_orders(&sym) {
            let detail = state.last_detail.get(&sym).cloned();
            publish_symbol_stand_down(
                state,
                bus,
                &sym,
                "[decision] stand_down: open order exists (no stacking)".to_string(),
                detail.as_ref(),
            );
            continue;
        }

        // Fee-aware pacing:
        // For flat symbols only, don't allow fresh entry consideration every tick unless
        // trade frequency is High. Exits from existing positions remain responsive.
        if !has_position && !entry_window_open(cfg.trade_frequency, state.tick, &sym) {
            let detail = state.last_detail.get(&sym).cloned();
            publish_symbol_stand_down(
                state,
                bus,
                &sym,
                format!(
                    "[decision] stand_down: entry window closed for trade_frequency={}",
                    cfg.trade_frequency.label()
                ),
                detail.as_ref(),
            );
            continue;
        }

        // Need pattern context (clone so we can still mutate state for truth-surface updates)
        let Some(p) = state.last_detail.get(&sym).cloned() else {
            continue;
        };

        // Optional: regime/status truth surface
        let status = state.last_status.get(&sym).cloned();

        let current_mark = state
            .pos_mark
            .get(&sym)
            .copied()
            .filter(|v| v.is_finite() && *v > OPEN_POS_EPS)
            .or_else(|| p.target_cone().map(|(p0, _, _)| p0));

        let ctx = StrategyContext {
            symbol: &sym,
            pos_qty: qty,
            pattern: Some(&p),
            status: status.as_ref(),
            current_mark,
            enter_conf: cfg.enter_conf,
            exit_conf: cfg.exit_conf,
            require_target_cone_for_entry: cfg.require_target_cone_for_entry,
            min_target_cone_upside_pct: cfg.min_target_cone_upside_pct,
            max_target_cone_width_ratio: cfg.max_target_cone_width_ratio,
            max_entry_dist_above_guide_bps: cfg.max_entry_dist_above_guide_bps,
            min_remaining_best_upside_bps: cfg.min_remaining_best_upside_bps,
        };

        let Some(si) = strat.on_tick(&ctx) else {
            continue;
        };

        match si.kind {
            StrategyIntentKind::StandDown => {
                publish_symbol_stand_down(state, bus, &sym, si.reason, Some(&p));
                continue;
            }
            StrategyIntentKind::EnterLong | StrategyIntentKind::ExitLong => {}
        }

        let (intent_str, pending_kind) = match si.kind {
            StrategyIntentKind::EnterLong => ("enter", IntentKind::EnterLong),
            StrategyIntentKind::ExitLong => ("exit", IntentKind::ExitLong),
            StrategyIntentKind::StandDown => unreachable!("handled above"),
        };

        // Early entry suppression:
        // if operator disabled entries (or kill is active), do not even emit an Enter intent.
        if pending_kind == IntentKind::EnterLong && !state.entries_allowed() {
            publish_symbol_stand_down(
                state,
                bus,
                &sym,
                format!("{} | entries disabled by operator/kill", si.reason),
                Some(&p),
            );
            continue;
        }

        // Min-hold gate (only blocks exits while position is open)
        if pending_kind == IntentKind::ExitLong && qty > OPEN_POS_EPS && cfg.min_hold_secs > 0 {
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

                    publish_symbol_stand_down(
                        state,
                        bus,
                        &sym,
                        format!("[decision] stand_down: exit blocked by min_hold: {rem}s remaining"),
                        Some(&p),
                    );
                    continue;
                }
            }
        }

        let intent = build_intent_status(&sym, intent_str, &si.reason, Some(&p));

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

fn build_scan_list(
    state: &EngineState,
    trade_all: bool,
    trade_frequency: TradeFrequency,
) -> Vec<String> {
    if !trade_all {
        return vec![state.focus.symbol.clone()];
    }

    let mut syms = state.symbols.clone();
    if syms.is_empty() {
        return syms;
    }

    if syms.len() > 1 {
        let start = (state.tick as usize) % syms.len();
        syms.rotate_left(start);
    }

    let max_scan = trade_frequency.max_scan_symbols_when_trade_all();
    let mut out: Vec<String> = if max_scan >= syms.len() {
        syms
    } else {
        syms.into_iter().take(max_scan).collect()
    };

    let mut seen: BTreeSet<String> = out.iter().cloned().collect();

    // Always keep focus symbol represented for operator UX.
    if !seen.contains(&state.focus.symbol) {
        out.push(state.focus.symbol.clone());
        seen.insert(state.focus.symbol.clone());
    }

    // Never starve active positions out of the scan set; exits should remain responsive.
    for (sym, qty) in state.pos_qty.iter() {
        if qty.abs() > OPEN_POS_EPS && !seen.contains(sym) {
            out.push(sym.clone());
            seen.insert(sym.clone());
        }
    }

    out
}

fn entry_window_open(trade_frequency: TradeFrequency, tick: u64, sym: &str) -> bool {
    let stride = trade_frequency.entry_tick_stride();
    if stride <= 1 {
        return true;
    }

    // Stable per-symbol phase so we don't line up all symbols on the same ticks.
    let phase = sym
        .bytes()
        .fold(0u64, |acc, b| acc.wrapping_add(b as u64))
        % stride;

    tick % stride == phase
}

fn build_intent_status(
    sym: &str,
    intent_str: &str,
    reason: &str,
    p: Option<&PatternTop>,
) -> IntentStatus {
    IntentStatus {
        symbol: sym.to_string(),
        intent: intent_str.to_string(),
        reason: reason.to_string(),
        pattern_name: p.map(|x| x.name.clone()),
        pattern_timeframe: p.map(|x| x.timeframe),
        pattern_bias: p.map(|x| x.bias),
        pattern_confidence: p.map(|x| x.confidence),
    }
}

fn publish_symbol_stand_down(
    state: &mut EngineState,
    bus: &hr_bus::Bus,
    sym: &str,
    reason: String,
    p: Option<&PatternTop>,
) {
    let intent = build_intent_status(sym, "stand_down", &reason, p);

    let changed = state
        .last_intent
        .get(sym)
        .map(|prev| prev != &intent)
        .unwrap_or(true);

    state.last_intent.insert(sym.to_string(), intent.clone());

    if changed {
        bus.publish_event(EngineEvent::Intent(intent));

        // Keep logs focused on the operator-selected symbol so multi-symbol scans
        // don't flood the bottom pane every tick.
        if sym == state.focus.symbol {
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Trace,
                symbol: Some(sym.to_string()),
                message: format!("Decision stand down: {reason}"),
            }));
        }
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