// crates/hr-engine/src/loops/ingest.rs

use crate::state::EngineState;
use hr_bus::EngineEvent;
use hr_core::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn wall_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::from_secs(0))
        .as_secs()
}

/// SIM “market heartbeat” + status publishing + candle-driven marks.
pub fn tick(state: &mut EngineState, bus: &hr_bus::Bus) {
    // ------------------------------------------------------------------
    // UI uptime should be wall-clock based (NOT SIM accelerated time)
    // ------------------------------------------------------------------
    let wall_now = wall_epoch_secs();
    state.bot.uptime_secs = wall_now.saturating_sub(state.start_epoch_secs);

    // pause auto-expire (still uses SIM time semantics)
    let now = state.now_epoch_secs();
    if let Some(until) = state.bot.pause_until_epoch_secs {
        if now >= until {
            // Pause window ended. If kill is active, remain paused until operator clears.
            state.bot.pause_until_epoch_secs = None;

            if state.kill_active {
                state.bot.state = BotState::Paused;

                bus.publish_event(EngineEvent::Log(LogEntry {
                    epoch_secs: now,
                    level: LogLevel::Warn,
                    symbol: None,
                    message: "Pause expired, but kill is still active (operator must clear)".to_string(),
                }));
            } else {
                state.bot.state = BotState::Watching;

                // Clear kill latch after the pause window ends so a new breach can kill again
                if state.kill_latched_until_epoch_secs == Some(until) {
                    state.kill_latched_until_epoch_secs = None;
                }

                bus.publish_event(EngineEvent::Log(LogEntry {
                    epoch_secs: now,
                    level: LogLevel::Info,
                    symbol: None,
                    message: "Pause expired".to_string(),
                }));
            }
        } else {
            state.bot.state = BotState::Paused;
        }
    }

    // Cooldown UX for focus symbol
    let focus = state.focus.symbol.clone();
    let rem = state.cooldown_remaining_secs(&focus);
    if state.bot.state == BotState::Cooldown && rem > 0 {
        state.bot.cooldown_symbol = Some(focus);
        state.bot.cooldown_remaining_secs = Some(rem);
    } else {
        state.bot.cooldown_symbol = None;
        state.bot.cooldown_remaining_secs = None;
    }

    // -------------------------------------------------------
    // Candle-driven synthetic market (accelerated SIM time)
    // -------------------------------------------------------

    // Advance SIM time by +1 sec per engine tick (200ms), so ~5x faster than wall time.
    let sim_now = state.sim_epoch_secs;
    state.sim_epoch_secs = state.sim_epoch_secs.wrapping_add(1);

    // Generate any new base candles that completed by sim_now, and refresh derived TFs.
    state
        .market
        .step(&mut state.rng, &mut state.candles, &state.symbols, sim_now);

    update_marks_equity_and_publish(state, bus);
}

/// Backtest ingest:
/// - advances SIM time by +1 sec per tick (same as SIM mode)
/// - applies any recorded base candles whose `ts_epoch_secs == sim_now`
/// - updates marks, equity, day pnl, publishes BotStatus
///
/// Pass an empty slice when there are no candle updates on this tick.
pub fn tick_backtest(state: &mut EngineState, bus: &hr_bus::Bus, candles_at_sim_now: &[Candle]) {
    // ------------------------------------------------------------------
    // UI uptime should be wall-clock based (NOT SIM accelerated time)
    // ------------------------------------------------------------------
    let wall_now = wall_epoch_secs();
    state.bot.uptime_secs = wall_now.saturating_sub(state.start_epoch_secs);

    // pause auto-expire (still uses SIM time semantics)
    let now = state.now_epoch_secs();
    if let Some(until) = state.bot.pause_until_epoch_secs {
        if now >= until {
            state.bot.pause_until_epoch_secs = None;

            if state.kill_active {
                state.bot.state = BotState::Paused;

                bus.publish_event(EngineEvent::Log(LogEntry {
                    epoch_secs: now,
                    level: LogLevel::Warn,
                    symbol: None,
                    message: "Pause expired, but kill is still active (operator must clear)".to_string(),
                }));
            } else {
                state.bot.state = BotState::Watching;

                if state.kill_latched_until_epoch_secs == Some(until) {
                    state.kill_latched_until_epoch_secs = None;
                }

                bus.publish_event(EngineEvent::Log(LogEntry {
                    epoch_secs: now,
                    level: LogLevel::Info,
                    symbol: None,
                    message: "Pause expired".to_string(),
                }));
            }
        } else {
            state.bot.state = BotState::Paused;
        }
    }

    // Cooldown UX for focus symbol
    let focus = state.focus.symbol.clone();
    let rem = state.cooldown_remaining_secs(&focus);
    if state.bot.state == BotState::Cooldown && rem > 0 {
        state.bot.cooldown_symbol = Some(focus);
        state.bot.cooldown_remaining_secs = Some(rem);
    } else {
        state.bot.cooldown_symbol = None;
        state.bot.cooldown_remaining_secs = None;
    }

    // -------------------------------------------------------
    // Candle-driven backtest feed (accelerated SIM time)
    // -------------------------------------------------------

    // Same time semantics as SIM ingest: use sim_now, then advance +1 sec.
    let sim_now = state.sim_epoch_secs;
    state.sim_epoch_secs = state.sim_epoch_secs.wrapping_add(1);

    // Apply any candles that occur at this sim bucket.
    // We only accept base timeframe candles; derived TFs are refreshed deterministically.
    let tf_base = state.candles.base_timeframe();
    for c in candles_at_sim_now {
        if c.timeframe != tf_base {
            continue;
        }
        if !c.is_sane() {
            continue;
        }
        // NOTE: We intentionally do not try to "catch up" missing candles here.
        // The backtest runner controls the tick schedule and candle delivery.
        state.candles.push_base_and_refresh(c.clone());
    }

    // Marks/equity/day pnl + BotStatus publish
    update_marks_equity_and_publish(state, bus);

    // Keep `sim_now` referenced so clippy doesn't complain if we toggle debug prints later.
    let _ = sim_now;
}

fn update_marks_equity_and_publish(state: &mut EngineState, bus: &hr_bus::Bus) {
    // Update mark prices from latest base close (fallback to any existing mark if cache empty)
    for sym in state.symbols.clone() {
        if let Some(px) = state
            .candles
            .latest_close(&sym, state.candles.base_timeframe())
        {
            state.pos_mark.insert(sym, px.max(0.0001));
        } else {
            // last-ditch fallback: keep current mark if any
            let m0 = *state.pos_mark.get(&sym).unwrap_or(&0.0);
            if m0.abs() < 1e-9 {
                state.pos_mark.insert(sym, 100.0);
            }
        }
    }

    // Equity + peak equity tracking (for drawdown limits)
    let eq = state.account_equity();
    if eq > state.account_peak_equity {
        state.account_peak_equity = eq;
    }

    // Day PnL (% + $) from account equity
    let pnl_abs = eq - state.account_start_equity;
    let pnl_pct = if state.account_start_equity.abs() < 1e-9 {
        0.0
    } else {
        (pnl_abs / state.account_start_equity) * 100.0
    };
    state.bot.day_pnl_abs = Some(pnl_abs);
    state.bot.day_pnl_pct = Some(pnl_pct);

    // publish bot status every tick
    bus.publish_event(EngineEvent::BotStatus(state.bot.clone()));
}