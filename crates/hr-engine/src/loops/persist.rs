// crates/hr-engine/src/loops/persist.rs

use crate::state::EngineState;
use hr_bus::EngineEvent;
use hr_core::*;
use hr_store::schema::JournalRecord;
use std::hash::{Hash, Hasher};

fn sig_debug<T: std::fmt::Debug>(v: &T) -> u64 {
    // Avoid requiring Hash on hr_core structs by hashing their Debug representation.
    // This is good enough for internal “dirty gate” snapshot suppression.
    let s = format!("{:?}", v);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Persist loop:
/// - If HOODRUNNER_JOURNAL is set, write JSONL records:
///   - ALL new base candles since last persist (lossless)
///   - periodic snapshots (intent/action/fills/orders/pattern/status/config)
///
/// Snapshot cadence:
/// - Default: every 10 ticks (cheap, GUI-friendly)
/// - If env HOODRUNNER_SNAPSHOT_EVERY_TICK=1: every tick (CLI/backtest-friendly)
pub fn tick(state: &mut EngineState, bus: &hr_bus::Bus) {
    let Some(j) = state.journal.as_mut() else {
        return;
    };

    let tf_base = state.candles.base_timeframe();

    // 1) Lossless candle persistence: write all base candles with ts > last_ts
    for sym in state.symbols.clone() {
        let last_ts = *state
            .last_persisted_base_candle_ts
            .get(&sym)
            .unwrap_or(&0);

        let candles = state.candles.get(&sym, tf_base);

        let mut max_ts = last_ts;
        for c in candles.iter() {
            if c.ts_epoch_secs > last_ts {
                let _ = j.append(&JournalRecord::Candle(c.clone()));
                max_ts = max_ts.max(c.ts_epoch_secs);
            }
        }

        if max_ts > last_ts {
            state
                .last_persisted_base_candle_ts
                .insert(sym.clone(), max_ts);
        }
    }

    // Snapshot cadence knob
    let every_tick = std::env::var("HOODRUNNER_SNAPSHOT_EVERY_TICK")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes"))
        .unwrap_or(false);

    let do_snapshot = if every_tick { true } else { state.tick % 10 == 0 };
    if !do_snapshot {
        return;
    }

    // 2) Persist “important” state snapshots
    let _ = j.append(&JournalRecord::Event(EngineEvent::BotStatus(
        state.bot.clone(),
    )));

    // NEW: config snapshot (dirty gated)
    let cfg_sig = sig_debug(&state.decision_cfg);
    if cfg_sig != state.last_persisted_decision_cfg_sig {
        let _ = j.append(&JournalRecord::Event(EngineEvent::DecisionConfig(
            state.decision_cfg.clone(),
        )));
        state.last_persisted_decision_cfg_sig = cfg_sig;
    }

    for sym in state.symbols.clone() {
        // --- Dirty-gated intent/action (reduces churn dramatically) ---
        if let Some(i) = state.last_intent.get(&sym).cloned() {
            let s = sig_debug(&i);
            let last = state
                .last_persisted_intent_sig
                .get(&sym)
                .copied()
                .unwrap_or(0);
            if s != last {
                let _ = j.append(&JournalRecord::Event(EngineEvent::Intent(i)));
                state.last_persisted_intent_sig.insert(sym.clone(), s);
            }
        }

        if let Some(a) = state.last_action.get(&sym).cloned() {
            let s = sig_debug(&a);
            let last = state
                .last_persisted_action_sig
                .get(&sym)
                .copied()
                .unwrap_or(0);
            if s != last {
                let _ = j.append(&JournalRecord::Event(EngineEvent::Action(a)));
                state.last_persisted_action_sig.insert(sym.clone(), s);
            }
        }

        // --- Dirty-gated PatternDetail (helps a lot when snapshot_every_tick=1) ---
        if let Some(st) = state.last_detail.get(&sym).cloned() {
            let s = sig_debug(&st);
            let last = state
                .last_persisted_detail_sig
                .get(&sym)
                .copied()
                .unwrap_or(0);
            if s != last {
                let _ = j.append(&JournalRecord::Event(EngineEvent::PatternDetail {
                    symbol: sym.clone(),
                    detail: st,
                }));
                state.last_persisted_detail_sig.insert(sym.clone(), s);
            }
        }

        // --- Truthful SymbolStatus (REAL regime), dirty-gated ---
        if let Some(status) = state.last_status.get(&sym).cloned() {
            let s = sig_debug(&status);
            let last = state
                .last_persisted_status_sig
                .get(&sym)
                .copied()
                .unwrap_or(0);
            if s != last {
                let _ = j.append(&JournalRecord::Event(EngineEvent::SymbolStatus(status)));
                state.last_persisted_status_sig.insert(sym.clone(), s);
            }
        }

        let orders_view = state
            .open_orders
            .get(&sym)
            .map(|v| v.iter().map(|o| o.view.clone()).collect::<Vec<_>>())
            .unwrap_or_default();

        let fills_view = state
            .recent_fills
            .get(&sym)
            .map(|d| d.iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();

        let _ = j.append(&JournalRecord::Event(EngineEvent::OrdersSnapshot {
            symbol: sym.clone(),
            orders: orders_view,
        }));
        let _ = j.append(&JournalRecord::Event(EngineEvent::FillsSnapshot {
            symbol: sym.clone(),
            fills: fills_view,
        }));

        let qty = *state.pos_qty.get(&sym).unwrap_or(&0.0);
        let avg = *state.pos_avg.get(&sym).unwrap_or(&0.0);
        let mark = *state.pos_mark.get(&sym).unwrap_or(&0.0);
        let upnl = if qty.abs() < 1e-9 {
            0.0
        } else {
            (mark - avg) * qty
        };

        let _ = j.append(&JournalRecord::Event(EngineEvent::Position(PositionStatus {
            symbol: sym.clone(),
            qty,
            avg_price: avg,
            mark_price: mark,
            unrealized_pnl: upnl,
        })));
    }

    let _ = j.flush();

    bus.publish_event(EngineEvent::Log(LogEntry {
        epoch_secs: state.now_epoch_secs(),
        level: LogLevel::Trace,
        symbol: None,
        message: if every_tick {
            "Persist: journal flushed (every tick)".to_string()
        } else {
            "Persist: journal flushed".to_string()
        },
    }));
}