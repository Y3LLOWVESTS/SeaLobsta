// crates/hr-engine/src/loops/exec.rs

use crate::state::{EngineState, IntentKind};
use hr_broker::{Broker, BrokerCaps};
use hr_broker_paper::{PaperBroker, PaperCtx};
use hr_bus::EngineEvent;
use hr_core::*;
use hr_exec::{
    build_plan, ExecContext, ExecIntent, ExecIntentKind, ExecReject, ExecSettings,
};
use hr_store::schema::JournalRecord;

const ENTRY_QTY_EPS: f64 = 1e-12;
const ENTRY_MIN_NOTIONAL_BUFFER_BPS: f64 = 25.0;
const ENTRY_MIN_NOTIONAL_BUFFER_ABS: f64 = 1e-9;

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
        // Flatten is a safety action: flatten ALL symbols with an open position.
        // (Focus-only flatten caused false safety in trade_all mode + kill episodes.)
        let mut total_orders = 0usize;

        let syms: Vec<String> = state.symbols.clone();
        for sym in syms {
            let qty = *state.pos_qty.get(&sym).unwrap_or(&0.0);
            if qty <= 1e-9 {
                continue;
            }

            let order_id = {
                let mut ctx = paper_ctx(state);
                broker.place_market(&mut ctx, &sym, OrderSide::Sell, qty)
            };
            total_orders += 1;

            // Truth surfaces (GUI/replay)
            let action = ActionStatus {
                symbol: sym.clone(),
                action: "flatten".to_string(),
                detail: format!("SIM market SELL {:.4} (ord #{order_id})", qty),
            };
            state.last_action.insert(sym.clone(), action.clone());
            bus.publish_event(EngineEvent::Action(action));

            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Warn,
                symbol: Some(sym.clone()),
                message: format!("Flatten executed (SIM): placed exit order #{order_id}"),
            }));

            // Durable plan event (so summary/report can join order_id -> fills)
            emit_exec_planned(
                state,
                bus,
                &sym,
                order_id,
                hr_exec::PlannedOrderKind::Flatten,
                OrderSide::Sell,
                OrderType::Market,
                qty,
                "operator: flatten(arm)".to_string(),
                "operator: flatten(arm)".to_string(),
                "operator: flatten(arm)".to_string(),
            );

            state.note_order_now(&sym);
        }

        bus.publish_event(EngineEvent::Log(LogEntry {
            epoch_secs: state.now_epoch_secs(),
            level: LogLevel::Warn,
            symbol: None,
            message: format!("Flatten(arm) executed across symbols: {total_orders} order(s) placed"),
        }));

        state.bot.flatten_armed = false;
        state.pending_intent = None;
        state.last_risk_verdict = None;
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
            state.set_cooldown_secs(&sym, state.decision_cfg.throttle.cooldown_after_exit_secs);
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Info,
                symbol: Some(sym.clone()),
                message: format!(
                    "Cooldown set: {sym} {}s (post-exit)",
                    state.decision_cfg.throttle.cooldown_after_exit_secs
                ),
            }));
        }
    }
}

fn execute_intent_if_approved(
    state: &mut EngineState,
    bus: &hr_bus::Bus,
    broker: &mut PaperBroker,
) {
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
        quote: Some(quote),
        pos_qty: *state.pos_qty.get(&sym).unwrap_or(&0.0),
        has_open_orders: state.has_open_orders(&sym),
        entry_qty_override,
        caps,
        settings,
    };

    let plan = match build_plan(&intent, &ctx) {
        Ok(p) => p,
        Err(rj) => {
            if is_benign_exec_reject(&rj) {
                publish_exec_deferred(state, bus, &sym, &rj.reason);
            } else {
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
                    state.set_cooldown_secs(
                        &sym,
                        state.decision_cfg.throttle.cooldown_after_reject_secs,
                    );
                    bus.publish_event(EngineEvent::Log(LogEntry {
                        epoch_secs: state.now_epoch_secs(),
                        level: LogLevel::Info,
                        symbol: Some(sym.clone()),
                        message: format!(
                            "Cooldown set: {sym} {}s (exec reject)",
                            state.decision_cfg.throttle.cooldown_after_reject_secs
                        ),
                    }));
                }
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

        // Durable ExecPlanned event (and persist immediately)
        emit_exec_planned(
            state,
            bus,
            &sym,
            order_id,
            o.kind,
            o.side,
            o.order_type,
            o.qty,
            pi.reason.clone(),
            v.reason.clone(),
            plan.exec_reason.clone(),
        );

        if let Some(adj) = extract_close_below_min(&plan.exec_reason) {
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Trace,
                symbol: Some(sym.clone()),
                message: format!("Exec close-only exception: {adj}"),
            }));
        }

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

/// Optional ATR sizing override (env-gated).
/// Mirrors the existing v0.1 behavior from the repo, but returns `Option<f64>` for ExecContext.
fn compute_entry_qty_override(
    state: &EngineState,
    sym: &str,
    mark: f64,
    caps: &BrokerCaps,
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

    let risk_per_trade = env_f64("HOODRUNNER_RISK_PER_TRADE")
        .unwrap_or(0.01)
        .clamp(0.0, 1.0);
    let stop_atr_mult = env_f64("HOODRUNNER_STOP_ATR_MULT").unwrap_or(2.0).max(0.01);
    let max_pos_frac = env_f64("HOODRUNNER_MAX_POS_FRAC")
        .unwrap_or(0.25)
        .clamp(0.0, 1.0);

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

    // Quantize ordinary sizing down first.
    qty = quantize_qty_down(qty, caps);

    // Then guarantee that the final override is still tradeable after precision.
    // This intentionally allows venue minima to slightly exceed the notional cap.
    if let Some(required) = min_tradeable_qty_buffered(mark, caps) {
        if qty + ENTRY_QTY_EPS < required {
            qty = required;
        }
    }

    if qty <= ENTRY_QTY_EPS {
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

fn quantize_qty_down(qty: f64, caps: &BrokerCaps) -> f64 {
    let Some(p) = caps.qty_precision else {
        return qty;
    };

    let factor = 10_f64.powi((p.min(12)) as i32);
    if !factor.is_finite() || factor <= 0.0 {
        return qty;
    }

    (qty * factor).floor() / factor
}

fn quantize_qty_up(qty: f64, caps: &BrokerCaps) -> f64 {
    let Some(p) = caps.qty_precision else {
        return qty;
    };

    let factor = 10_f64.powi((p.min(12)) as i32);
    if !factor.is_finite() || factor <= 0.0 {
        return qty;
    }

    (qty * factor).ceil() / factor
}

fn buffered_min_notional(minn: f64) -> f64 {
    if !minn.is_finite() || minn <= 0.0 {
        return minn;
    }

    (minn * (1.0 + (ENTRY_MIN_NOTIONAL_BUFFER_BPS / 10_000.0)))
        + ENTRY_MIN_NOTIONAL_BUFFER_ABS
}

fn min_tradeable_qty_buffered(mark: f64, caps: &BrokerCaps) -> Option<f64> {
    if !mark.is_finite() || mark <= 0.0 {
        return None;
    }

    let mut qty = 0.0_f64;

    if let Some(minq) = caps.min_qty {
        if minq.is_finite() && minq > 0.0 {
            qty = qty.max(minq);
        }
    }

    if let Some(minn) = caps.min_notional {
        if minn.is_finite() && minn > 0.0 {
            qty = qty.max(buffered_min_notional(minn) / mark);
        }
    }

    if qty <= 0.0 || !qty.is_finite() {
        None
    } else {
        Some(quantize_qty_up(qty, caps))
    }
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
    std::env::var(k)
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
}

fn emit_exec_planned(
    state: &mut EngineState,
    bus: &hr_bus::Bus,
    symbol: &str,
    order_id: OrderId,
    kind: hr_exec::PlannedOrderKind,
    side: OrderSide,
    order_type: OrderType,
    qty: f64,
    intent_reason: String,
    risk_reason: String,
    exec_reason: String,
) {
    let qty_src = extract_qty_src(&exec_reason);

    let plan = hr_bus::ExecPlanView {
        epoch_secs: state.now_epoch_secs(),
        order_id,
        kind: match kind {
            hr_exec::PlannedOrderKind::Entry => "entry".to_string(),
            hr_exec::PlannedOrderKind::Exit => "exit".to_string(),
            hr_exec::PlannedOrderKind::Flatten => "flatten".to_string(),
        },
        side,
        order_type,
        qty,
        qty_src,
        intent_reason,
        risk_reason,
        exec_reason,
    };

    let ev = EngineEvent::ExecPlanned {
        symbol: symbol.to_string(),
        plan: plan.clone(),
    };

    // Publish for live GUI
    bus.publish_event(ev.clone());

    // Persist immediately so paper/backtest journals contain the plan even if snapshot cadence is low.
    if let Some(j) = state.journal.as_mut() {
        let rec = JournalRecord::Event(ev);
        let _ = j.append(&rec);
    }
}

/// Parse qty source from exec_reason (emitted by hr-exec).
/// Expected formats include `qty_src=override` or `qty_src=legacy`.
fn extract_qty_src(exec_reason: &str) -> Option<String> {
    let needle = "qty_src=";
    let i = exec_reason.find(needle)?;
    let rest = &exec_reason[i + needle.len()..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == ';' || c == ',' || c == ')')
        .unwrap_or(rest.len());
    let v = rest[..end].trim();
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

fn extract_close_below_min(exec_reason: &str) -> Option<&'static str> {
    if exec_reason.contains("qty_adj=close_below_min_qty_notional") {
        Some("close_below_min_qty_notional")
    } else if exec_reason.contains("qty_adj=close_below_min_notional") {
        Some("close_below_min_notional")
    } else if exec_reason.contains("qty_adj=close_below_min_qty") {
        Some("close_below_min_qty")
    } else {
        None
    }
}

fn is_benign_exec_reject(rj: &ExecReject) -> bool {
    !rj.apply_reject_cooldown || rj.reason.contains("open order exists")
}

fn publish_exec_deferred(state: &mut EngineState, bus: &hr_bus::Bus, sym: &str, reason: &str) {
    let detail = format!("defer: {}", reason);

    let already_same = state
        .last_action
        .get(sym)
        .map(|a| a.action == "defer" && a.detail == detail)
        .unwrap_or(false);

    if already_same {
        return;
    }

    let action = ActionStatus {
        symbol: sym.to_string(),
        action: "defer".to_string(),
        detail: detail.clone(),
    };
    state.last_action.insert(sym.to_string(), action.clone());
    bus.publish_event(EngineEvent::Action(action));

    bus.publish_event(EngineEvent::Log(LogEntry {
        epoch_secs: state.now_epoch_secs(),
        level: LogLevel::Trace,
        symbol: Some(sym.to_string()),
        message: format!("Exec deferred: {}", reason),
    }));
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