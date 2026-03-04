// crates/hr-engine/src/loops/exec.rs

use crate::state::{EngineState, IntentKind};
use hr_bus::EngineEvent;
use hr_core::*;
use std::collections::BTreeMap;

// Broker seam (SIM)
use hr_broker::Broker;
use hr_broker_paper::{PaperBroker, PaperCtx};

// Exec policy seam
use hr_exec::{build_plan, ExecContext, ExecIntent, ExecIntentKind, ExecSettings};

pub fn tick(state: &mut EngineState, bus: &hr_bus::Bus) {
    let mut broker = PaperBroker::new();

    if state.bot.cancel_all_armed {
        let mut ctx = paper_ctx(state);
        let total = broker.cancel_all(&mut ctx, None);

        bus.publish_event(EngineEvent::Log(LogEntry {
            epoch_secs: state.now_epoch_secs(),
            level: LogLevel::Warn,
            symbol: None,
            message: format!("Cancel-All executed (SIM): canceled {total} open orders"),
        }));

        state.bot.cancel_all_armed = false;
    }

    if state.bot.flatten_armed {
        let sym = state.focus.symbol.clone();
        let qty = *state.pos_qty.get(&sym).unwrap_or(&0.0);

        if qty > 1e-9 {
            let mut ctx = paper_ctx(state);
            let order_id = broker.place_market(&mut ctx, &sym, OrderSide::Sell, qty);

            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Warn,
                symbol: Some(sym.clone()),
                message: format!("Flatten executed (SIM): placed exit order #{order_id}"),
            }));

            state.note_order_now(&sym);
        }

        state.bot.flatten_armed = false;
    }

    execute_intent_if_approved(state, bus, &mut broker);

    // Tick + fill open orders for each symbol
    let symbols = state.symbols.clone();
    for sym in symbols {
        // IMPORTANT: read mark BEFORE taking mutable borrows via paper_ctx(state)
        let mark = *state.pos_mark.get(&sym).unwrap_or(&0.0);

        let exited_to_flat = {
            let mut ctx = paper_ctx(state);
            broker.tick_symbol_orders_and_fill(&mut ctx, &sym, mark, bus)
        };

        if exited_to_flat {
            state.set_cooldown_secs(&sym, EngineState::COOLDOWN_AFTER_EXIT_SECS);
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Info,
                symbol: Some(sym.clone()),
                message: format!(
                    "Cooldown set: {sym} {}s (post-exit)",
                    EngineState::COOLDOWN_AFTER_EXIT_SECS
                ),
            }));
        }
    }
}

fn execute_intent_if_approved(state: &mut EngineState, bus: &hr_bus::Bus, broker: &mut PaperBroker) {
    let Some(pi) = state.pending_intent.clone() else {
        return;
    };
    let Some(v) = state.last_risk_verdict.clone() else {
        return;
    };

    if !v.approved {
        state.pending_intent = None;
        return;
    }

    let sym = pi.symbol.clone();
    let mark = *state.pos_mark.get(&sym).unwrap_or(&0.0);

    let ek = match pi.kind {
        IntentKind::EnterLong => ExecIntentKind::EnterLong,
        IntentKind::ExitLong => ExecIntentKind::ExitLong,
    };

    let intent = ExecIntent {
        symbol: sym.clone(),
        kind: ek,
        reason: pi.reason.clone(),
    };

    // v0.1 quote proxy (SIM uses mark as bid/ask)
    let quote = Quote {
        symbol: sym.clone(),
        bid: mark,
        ask: mark,
        mark,
        epoch_secs: state.now_epoch_secs(),
    };

    let caps = broker.caps();
    let settings = ExecSettings::default();

    // ATR sizing override (optional, env-gated)
    let entry_qty_override = match pi.kind {
        IntentKind::EnterLong => compute_entry_qty_override(state, &sym, mark, &caps),
        IntentKind::ExitLong => None,
    };

    let ctx = ExecContext {
        quote: Some(quote.clone()),
        pos_qty: *state.pos_qty.get(&sym).unwrap_or(&0.0),
        has_open_orders: state.has_open_orders(&sym),
        entry_qty_override,
        caps,
        settings,
    };

    let plan = match build_plan(&intent, &ctx) {
        Ok(p) => p,
        Err(rj) => {
            let action = ActionStatus {
                symbol: sym.clone(),
                action: "reject".to_string(),
                detail: format!("reject: {}", rj.reason),
            };
            state.last_action.insert(sym.clone(), action.clone());
            bus.publish_event(EngineEvent::Action(action));

            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Trace,
                symbol: Some(sym.clone()),
                message: format!("Exec rejected: {}", rj.reason),
            }));

            if rj.apply_reject_cooldown {
                state.set_cooldown_secs(&sym, EngineState::COOLDOWN_AFTER_REJECT_SECS);
                bus.publish_event(EngineEvent::Log(LogEntry {
                    epoch_secs: state.now_epoch_secs(),
                    level: LogLevel::Info,
                    symbol: Some(sym.clone()),
                    message: format!(
                        "Cooldown set: {sym} {}s (exec reject)",
                        EngineState::COOLDOWN_AFTER_REJECT_SECS
                    ),
                }));
            }

            state.pending_intent = None;
            state.last_risk_verdict = None;
            return;
        }
    };

    // Execute the plan (v0.1: market-only, single order)
    for o in plan.orders.iter() {
        let order_id = {
            let mut pctx = paper_ctx(state);
            broker.place_market(&mut pctx, &o.symbol, o.side, o.qty)
        };

        // Stamp entry time for min-hold gate
        if matches!(pi.kind, IntentKind::EnterLong) {
            state
                .last_entry_epoch_secs
                .insert(sym.clone(), state.now_epoch_secs());
        }

        let action = ActionStatus {
            symbol: sym.clone(),
            action: "place".to_string(),
            detail: format!(
                "SIM {} {} {:.4} @ {:.2} (exec={})",
                o.order_type.label(),
                o.side.label(),
                o.qty,
                mark,
                plan.exec_reason
            ),
        };
        state.last_action.insert(sym.clone(), action.clone());
        bus.publish_event(EngineEvent::Action(action));

        let human = match o.kind {
            hr_exec::PlannedOrderKind::Entry => "entry",
            hr_exec::PlannedOrderKind::Exit => "exit",
            hr_exec::PlannedOrderKind::Flatten => "flatten",
        };

        bus.publish_event(EngineEvent::Log(LogEntry {
            epoch_secs: state.now_epoch_secs(),
            level: LogLevel::Info,
            symbol: Some(sym.clone()),
            message: format!(
                "Placed {human} order #{order_id} ({}) [risk={}] [exec={}]",
                pi.reason, v.reason, plan.exec_reason
            ),
        }));

        state.note_order_now(&sym);

        match pi.kind {
            IntentKind::EnterLong => state.bot.state = BotState::Managing,
            IntentKind::ExitLong => state.bot.state = BotState::Cooldown,
        }
    }

    state.pending_intent = None;
    state.last_risk_verdict = None;
}

/// Optional ATR sizing override:
/// - enabled with `HOODRUNNER_ATR_SIZING=1`
/// - uses `HOODRUNNER_RISK_PER_TRADE`, `HOODRUNNER_STOP_ATR_MULT`, `HOODRUNNER_MAX_POS_FRAC`
/// - floors to broker qty precision so strict precision won’t reject
fn compute_entry_qty_override(
    state: &EngineState,
    sym: &str,
    mark: f64,
    caps: &hr_broker::BrokerCaps,
) -> Option<f64> {
    if !env_bool("HOODRUNNER_ATR_SIZING") {
        return None;
    }

    if !mark.is_finite() || mark <= 0.0 {
        return None;
    }

    // Prefer base timeframe ATR (available earliest, deterministic)
    let tf = state.candles.base_timeframe();
    let fs = state.features.get(&(sym.to_string(), tf))?;

    let atr = fs.atr;
    if !atr.is_finite() || atr <= 0.0 {
        return None;
    }

    let equity = account_equity_estimate(state);
    if !equity.is_finite() || equity <= 0.0 {
        return None;
    }

    let risk_per_trade = env_f64("HOODRUNNER_RISK_PER_TRADE").unwrap_or(0.01).clamp(0.0, 1.0);
    let stop_atr_mult = env_f64("HOODRUNNER_STOP_ATR_MULT").unwrap_or(2.0).max(0.01);
    let max_pos_frac = env_f64("HOODRUNNER_MAX_POS_FRAC").unwrap_or(0.25).clamp(0.0, 1.0);

    // Risk $ per trade
    let risk_dollars = equity * risk_per_trade;

    // $ risk per 1 unit of base asset (stop distance in price units)
    let stop_dist = stop_atr_mult * atr;
    if stop_dist <= 0.0 || !stop_dist.is_finite() {
        return None;
    }

    let mut qty = risk_dollars / stop_dist;

    // Cap notional exposure
    let max_notional = equity * max_pos_frac;
    let qty_cap = max_notional / mark;
    if qty_cap.is_finite() && qty_cap > 0.0 {
        qty = qty.min(qty_cap);
    }

    if !qty.is_finite() || qty <= 0.0 {
        return None;
    }

    // Floor to broker precision so strict precision won't reject.
    if let Some(p) = caps.qty_precision {
        let factor = 10_f64.powi((p.min(12)) as i32);
        if factor.is_finite() && factor > 0.0 {
            qty = (qty * factor).floor() / factor;
        }
    }

    if qty <= 0.0 {
        None
    } else {
        Some(qty)
    }
}

fn account_equity_estimate(state: &EngineState) -> f64 {
    let mut eq = state.account_cash + state.account_realized_pnl;
    for (sym, qty) in state.pos_qty.iter() {
        let mark = *state.pos_mark.get(sym).unwrap_or(&0.0);
        if mark.is_finite() && *qty != 0.0 {
            eq += qty * mark;
        }
    }
    eq
}

fn env_bool(k: &str) -> bool {
    std::env::var(k)
        .ok()
        .map(|v| {
            let s = v.trim();
            s == "1"
                || s.eq_ignore_ascii_case("true")
                || s.eq_ignore_ascii_case("yes")
                || s.eq_ignore_ascii_case("y")
                || s.eq_ignore_ascii_case("on")
        })
        .unwrap_or(false)
}

fn env_f64(k: &str) -> Option<f64> {
    std::env::var(k).ok().and_then(|s| s.trim().parse::<f64>().ok())
}

fn paper_ctx(state: &mut EngineState) -> PaperCtx<'_> {
    PaperCtx {
        now_epoch_secs: state.now_epoch_secs(),
        rng: &mut state.rng,
        next_order_id: &mut state.next_order_id,
        next_fill_id: &mut state.next_fill_id,
        open_orders: &mut state.open_orders,
        recent_fills: &mut state.recent_fills,
        pos_qty: &mut state.pos_qty,
        pos_avg: &mut state.pos_avg,
        account_cash: &mut state.account_cash,
        account_realized_pnl: &mut state.account_realized_pnl,
    }
}

// Ensure this file still compiles even if clippy warns about unused imports in future.
#[allow(dead_code)]
fn _touch(_: &BTreeMap<String, String>) {}