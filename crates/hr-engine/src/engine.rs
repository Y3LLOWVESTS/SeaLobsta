// crates/hr-engine/src/engine.rs

use crate::context::parse_timeframe_label;
use crate::loops;
use crate::state::EngineState;
use hr_bus::{EngineCommand, EngineEvent};
use hr_core::*;
use hr_store::schema::JournalRecord;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use tokio::sync::broadcast;

pub fn spawn_sim_engine(bus: hr_bus::Bus) {
    std::thread::spawn(move || {
        let mut state = EngineState::new();
        let mut cmd_rx = bus.subscribe_cmds();

        // Prepare persist tap before any initial events so selected logs/events are
        // visible from tick 0.
        loops::persist::prepare(&bus);

        // publish initial config snapshot so GUI + replay have truth from tick 0
        bus.publish_event(EngineEvent::DecisionConfig(state.decision_cfg.clone()));

        loop {
            // Drain commands (non-blocking)
            loop {
                match cmd_rx.try_recv() {
                    Ok(cmd) => apply_cmd(&mut state, &bus, cmd),
                    Err(broadcast::error::TryRecvError::Empty) => break,
                    Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                    Err(broadcast::error::TryRecvError::Closed) => break,
                }
            }

            // Pipeline tick order (stable seams)
            loops::ingest::tick(&mut state, &bus);
            loops::feature::tick(&mut state, &bus);
            loops::pattern::tick(&mut state, &bus);
            loops::decision::tick(&mut state, &bus);
            loops::risk::tick(&mut state, &bus);
            loops::exec::tick(&mut state, &bus);
            loops::reconcile::tick(&mut state, &bus);
            loops::persist::tick(&mut state, &bus);

            state.tick = state.tick.wrapping_add(1);
            std::thread::sleep(Duration::from_millis(200));
        }
    });
}

/// Run the SIM engine for an exact number of ticks (no sleep).
/// This is ideal for fast, deterministic capture without long wall-clock waits.
pub fn run_sim_ticks(bus: hr_bus::Bus, ticks: u64) {
    let mut state = EngineState::new();
    let mut cmd_rx = bus.subscribe_cmds();

    // Prepare persist tap before any initial events so selected logs/events are
    // visible from tick 0.
    loops::persist::prepare(&bus);

    // publish initial config snapshot so capture journals the config early
    bus.publish_event(EngineEvent::DecisionConfig(state.decision_cfg.clone()));

    for _ in 0..ticks {
        // Drain commands (non-blocking)
        loop {
            match cmd_rx.try_recv() {
                Ok(cmd) => apply_cmd(&mut state, &bus, cmd),
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(broadcast::error::TryRecvError::Closed) => break,
            }
        }

        // Pipeline tick order (stable seams)
        loops::ingest::tick(&mut state, &bus);
        loops::feature::tick(&mut state, &bus);
        loops::pattern::tick(&mut state, &bus);
        loops::decision::tick(&mut state, &bus);
        loops::risk::tick(&mut state, &bus);
        loops::exec::tick(&mut state, &bus);
        loops::reconcile::tick(&mut state, &bus);
        loops::persist::tick(&mut state, &bus);

        state.tick = state.tick.wrapping_add(1);
    }
}

#[derive(Debug, Clone)]
pub struct BacktestOptions {
    /// Extra ticks to run after the final candle timestamp.
    /// This lets orders/fills settle before we stop.
    pub post_ticks: u64,
    /// Optional hard cap (useful for huge journals).
    pub max_ticks: Option<u64>,
}

impl Default for BacktestOptions {
    fn default() -> Self {
        Self {
            post_ticks: 60,
            max_ticks: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BacktestStats {
    pub ticks: u64,
    pub candle_records: u64,
    pub first_candle_ts: Option<u64>,
    pub last_candle_ts: Option<u64>,
}

/// TRUE backtest runner (recompute):
/// - reads Candle records from an input journal
/// - runs the engine deterministically using those candles (no MarketSim stepping)
/// - optionally writes a NEW output journal (for report + GUI replay)
pub fn run_backtest_from_journal(
    bus: hr_bus::Bus,
    input: impl AsRef<Path>,
    output_journal: Option<std::path::PathBuf>,
    opts: BacktestOptions,
) -> std::io::Result<BacktestStats> {
    let input = input.as_ref();

    // 1) Load candle stream
    let mut by_ts: BTreeMap<u64, Vec<Candle>> = BTreeMap::new();
    let mut candle_records: u64 = 0;
    let mut first_cfg: Option<DecisionConfig> = None;

    let reader = hr_store::read_jsonl(input)?;
    for rec in reader {
        match rec {
            JournalRecord::Candle(c) => {
                candle_records += 1;
                by_ts.entry(c.ts_epoch_secs).or_default().push(c);
            }
            JournalRecord::Event(ev) => {
                if first_cfg.is_none() {
                    if let EngineEvent::DecisionConfig(cfg) = ev {
                        first_cfg = Some(cfg);
                    }
                }
            }
        }
    }

    let first_ts = by_ts.keys().next().copied();
    let last_ts = by_ts.keys().next_back().copied();

    let Some(start_ts) = first_ts else {
        return Ok(BacktestStats {
            ticks: 0,
            candle_records,
            first_candle_ts: None,
            last_candle_ts: None,
        });
    };

    let end_ts = last_ts.unwrap_or(start_ts);

    // 2) Init engine state and optionally override DecisionConfig from input
    let mut state = EngineState::new();
    state.sim_epoch_secs = start_ts;

    if let Some(cfg) = first_cfg {
        state.decision_cfg = cfg.sanitized();
    }

    // 3) Output journal (optional)
    if let Some(out) = output_journal {
        state.journal = Some(hr_store::JsonlJournal::open(out)?);
    } else {
        state.journal = None;
    }

    // Prepare persist tap before any initial events so selected logs/events are
    // visible from tick 0.
    loops::persist::prepare(&bus);

    // Publish initial config snapshot so output journals have truth from tick 0
    bus.publish_event(EngineEvent::DecisionConfig(state.decision_cfg.clone()));

    // 4) Tick schedule
    let mut total_ticks = end_ts
        .saturating_sub(start_ts)
        .saturating_add(1)
        .saturating_add(opts.post_ticks);

    if let Some(max) = opts.max_ticks {
        total_ticks = total_ticks.min(max);
    }

    for _ in 0..total_ticks {
        let sim_now = state.sim_epoch_secs;
        let candles = by_ts.get(&sim_now).map(|v| v.as_slice()).unwrap_or(&[]);

        loops::ingest::tick_backtest(&mut state, &bus, candles);
        loops::feature::tick(&mut state, &bus);
        loops::pattern::tick(&mut state, &bus);
        loops::decision::tick(&mut state, &bus);
        loops::risk::tick(&mut state, &bus);
        loops::exec::tick(&mut state, &bus);
        loops::reconcile::tick(&mut state, &bus);
        loops::persist::tick(&mut state, &bus);

        state.tick = state.tick.wrapping_add(1);
    }

    // Best-effort flush at end.
    if let Some(j) = state.journal.as_mut() {
        let _ = j.flush_and_sync();
    }

    Ok(BacktestStats {
        ticks: total_ticks,
        candle_records,
        first_candle_ts: Some(start_ts),
        last_candle_ts: Some(end_ts),
    })
}

fn apply_cmd(state: &mut EngineState, bus: &hr_bus::Bus, cmd: EngineCommand) {
    match cmd {
        EngineCommand::SetEntriesDisabled(v) => {
            state.bot.entries_disabled = v;
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Info,
                symbol: None,
                message: format!("Entries disabled = {v}"),
            }));
        }
        EngineCommand::ArmCancelAll(v) => {
            state.bot.cancel_all_armed = v;
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Warn,
                symbol: None,
                message: format!("Cancel-All armed = {v} (SIM)"),
            }));
        }
        EngineCommand::ArmFlatten(v) => {
            state.bot.flatten_armed = v;
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Warn,
                symbol: None,
                message: format!("Flatten armed = {v} (SIM)"),
            }));
        }
        EngineCommand::PauseForSecs(secs) => {
            let until = state.now_epoch_secs().saturating_add(secs);
            state.bot.pause_until_epoch_secs = Some(until);
            state.bot.state = BotState::Paused;
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Info,
                symbol: None,
                message: format!("Paused for {secs}s"),
            }));
        }
        EngineCommand::ClearPause => {
            state.bot.pause_until_epoch_secs = None;
            state.bot.state = BotState::Watching;

            // ClearPause also clears the active kill episode.
            state.kill_active = false;
            state.kill_reason = None;
            state.kill_latched_until_epoch_secs = None;

            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Info,
                symbol: None,
                message: "Pause cleared".to_string(),
            }));
        }
        EngineCommand::SelectSymbol(sym) => {
            state.focus.symbol = sym.clone();
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Trace,
                symbol: Some(sym),
                message: "Focus symbol selected".to_string(),
            }));
        }
        EngineCommand::SelectTimeframe(tf_label) => {
            if let Some(tf) = parse_timeframe_label(&tf_label) {
                state.focus.timeframe = tf;
                bus.publish_event(EngineEvent::Log(LogEntry {
                    epoch_secs: state.now_epoch_secs(),
                    level: LogLevel::Trace,
                    symbol: Some(state.focus.symbol.clone()),
                    message: format!("Focus timeframe selected = {}", tf.label()),
                }));
            } else {
                bus.publish_event(EngineEvent::Log(LogEntry {
                    epoch_secs: state.now_epoch_secs(),
                    level: LogLevel::Warn,
                    symbol: Some(state.focus.symbol.clone()),
                    message: format!("Unknown timeframe label: {tf_label}"),
                }));
            }
        }

        EngineCommand::SetDecisionConfig(cfg) => {
            state.decision_cfg = cfg.clone().sanitized();
            bus.publish_event(EngineEvent::DecisionConfig(state.decision_cfg.clone()));
            bus.publish_event(EngineEvent::Log(LogEntry {
                epoch_secs: state.now_epoch_secs(),
                level: LogLevel::Info,
                symbol: None,
                message: format!(
                    "DecisionConfig applied: strategy={} enter_conf={:.2} exit_conf={:.2} trade_all={} min_hold_secs={}",
                    state.decision_cfg.strategy.label(),
                    state.decision_cfg.enter_conf,
                    state.decision_cfg.exit_conf,
                    state.decision_cfg.trade_all,
                    state.decision_cfg.min_hold_secs
                ),
            }));
        }
    }
}