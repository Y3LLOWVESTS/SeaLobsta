use hr_bus::{Bus, EngineCommand, EngineEvent};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const POSITION_EPS: f64 = 1e-9;

#[derive(Debug, Clone, Copy)]
pub struct RunFinalizeOptions {
    /// If true, the wall-clock runner will attempt a controlled end-of-run:
    /// disable entries, cancel open orders, arm flatten, then drain until flat
    /// (or until `drain_secs` expires).
    pub flatten_at_end: bool,

    /// Maximum additional wall-clock seconds to wait for flatten/drain.
    pub drain_secs: u64,
}

impl Default for RunFinalizeOptions {
    fn default() -> Self {
        Self {
            flatten_at_end: false,
            drain_secs: 0,
        }
    }
}

#[derive(Debug, Default, Clone)]
struct LiveRunState {
    pos_qty_by_symbol: BTreeMap<String, f64>,
    open_orders_by_symbol: BTreeMap<String, usize>,
}

impl LiveRunState {
    fn observe(&mut self, ev: &EngineEvent) {
        match ev {
            EngineEvent::Position(p) => {
                self.pos_qty_by_symbol.insert(p.symbol.clone(), p.qty);
            }
            EngineEvent::OrdersSnapshot { symbol, orders } => {
                // OrdersSnapshot in this SIM surface is the operator-facing “open orders now”
                // snapshot, so the vector length is the open-order count for the symbol.
                self.open_orders_by_symbol
                    .insert(symbol.clone(), orders.len());
            }
            _ => {}
        }
    }

    fn has_open_positions(&self) -> bool {
        self.pos_qty_by_symbol
            .values()
            .any(|qty| qty.abs() > POSITION_EPS)
    }

    fn has_open_orders(&self) -> bool {
        self.open_orders_by_symbol.values().any(|n| *n > 0)
    }

    fn has_exposure(&self) -> bool {
        self.has_open_positions() || self.has_open_orders()
    }

    fn is_flat_and_drained(&self) -> bool {
        !self.has_open_positions() && !self.has_open_orders()
    }

    fn open_position_count(&self) -> usize {
        self.pos_qty_by_symbol
            .values()
            .filter(|qty| qty.abs() > POSITION_EPS)
            .count()
    }

    fn open_order_count(&self) -> usize {
        self.open_orders_by_symbol.values().copied().sum()
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct FinalizeReport {
    attempted: bool,
    flat_and_drained: bool,
    timed_out: bool,
}

fn is_empty_err(e: &impl std::fmt::Debug) -> bool {
    let s = format!("{:?}", e);
    s.contains("Empty")
}

fn is_lagged_err(e: &impl std::fmt::Debug) -> bool {
    let s = format!("{:?}", e);
    s.contains("Lagged")
}

fn is_closed_err(e: &impl std::fmt::Debug) -> bool {
    let s = format!("{:?}", e);
    s.contains("Closed")
}

fn apply_env_overrides(journal: Option<String>, symbol: Option<String>, timeframe: Option<String>) {
    if let Some(p) = journal {
        std::env::set_var("HOODRUNNER_JOURNAL", p);
    }
    if let Some(sym) = symbol {
        std::env::set_var("HOODRUNNER_FOCUS_SYMBOL", sym);
    }
    if let Some(tf) = timeframe {
        std::env::set_var("HOODRUNNER_FOCUS_TIMEFRAME", tf);
    }
}

fn finalize_wall_clock_run(
    bus: &Bus,
    live: &mut LiveRunState,
    events_seen: &mut u64,
    opts: RunFinalizeOptions,
    mut drain_once: impl FnMut(&mut LiveRunState, &mut u64),
) -> FinalizeReport {
    if !opts.flatten_at_end || opts.drain_secs == 0 {
        return FinalizeReport::default();
    }

    if !live.has_exposure() {
        println!("hr-cli: finalize skipped (already flat / no open orders)");
        return FinalizeReport {
            attempted: true,
            flat_and_drained: true,
            timed_out: false,
        };
    }

    println!(
        "hr-cli: finalize start -> disable entries, cancel open orders, flatten; drain_secs={}",
        opts.drain_secs
    );

    bus.publish_cmd(EngineCommand::SetEntriesDisabled(true));
    bus.publish_cmd(EngineCommand::ArmCancelAll(true));
    bus.publish_cmd(EngineCommand::ArmFlatten(true));

    let t0 = Instant::now();
    let deadline = Duration::from_secs(opts.drain_secs);
    let mut last_print = Instant::now();

    loop {
        drain_once(live, events_seen);

        if live.is_flat_and_drained() {
            println!(
                "hr-cli: finalize complete -> flat_and_drained=yes open_pos={} open_orders={}",
                live.open_position_count(),
                live.open_order_count()
            );
            return FinalizeReport {
                attempted: true,
                flat_and_drained: true,
                timed_out: false,
            };
        }

        if t0.elapsed() >= deadline {
            println!(
                "hr-cli: finalize timeout -> flat_and_drained=no open_pos={} open_orders={}",
                live.open_position_count(),
                live.open_order_count()
            );
            return FinalizeReport {
                attempted: true,
                flat_and_drained: false,
                timed_out: true,
            };
        }

        if last_print.elapsed() >= Duration::from_secs(1) {
            println!(
                "hr-cli: finalizing... open_pos={} open_orders={} events_seen={}",
                live.open_position_count(),
                live.open_order_count(),
                events_seen
            );
            last_print = Instant::now();
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Wall-clock headless runner (existing behavior).
pub fn run_headless(
    journal: Option<String>,
    symbol: Option<String>,
    timeframe: Option<String>,
    secs: u64,
) -> anyhow::Result<()> {
    run_headless_with_options(
        journal,
        symbol,
        timeframe,
        secs,
        RunFinalizeOptions::default(),
    )
}

pub fn run_headless_with_options(
    journal: Option<String>,
    symbol: Option<String>,
    timeframe: Option<String>,
    secs: u64,
    finalize: RunFinalizeOptions,
) -> anyhow::Result<()> {
    apply_env_overrides(journal, symbol, timeframe);

    let bus = Bus::new(4096);

    // Subscribe BEFORE spawning so we don't miss early events.
    let mut rx = bus.subscribe_events();

    hr_engine::spawn_sim_engine(bus.clone());

    let t0 = Instant::now();
    let dur = Duration::from_secs(secs);

    let mut events_seen: u64 = 0;
    let mut last_print = Instant::now();
    let mut live = LiveRunState::default();

    let mut drain_once = |live: &mut LiveRunState, events_seen: &mut u64| loop {
        match rx.try_recv() {
            Ok(ev) => {
                *events_seen += 1;
                live.observe(&ev);
            }
            Err(e) if is_empty_err(&e) => break,
            Err(e) if is_lagged_err(&e) => continue,
            Err(e) if is_closed_err(&e) => break,
            Err(_) => break,
        }
    };

    while t0.elapsed() < dur {
        drain_once(&mut live, &mut events_seen);

        if last_print.elapsed() >= Duration::from_secs(1) {
            println!("hr-cli: running... events_seen={}", events_seen);
            last_print = Instant::now();
        }

        std::thread::sleep(Duration::from_millis(50));
    }

    let finalize_report =
        finalize_wall_clock_run(&bus, &mut live, &mut events_seen, finalize, &mut drain_once);

    if finalize_report.attempted {
        println!(
            "hr-cli: done. events_seen={} finalize_flat_and_drained={} finalize_timed_out={}",
            events_seen,
            if finalize_report.flat_and_drained {
                "yes"
            } else {
                "no"
            },
            if finalize_report.timed_out { "yes" } else { "no" }
        );
    } else {
        println!("hr-cli: done. events_seen={}", events_seen);
    }

    Ok(())
}

/// Fast deterministic runner (no wall-clock waiting).
pub fn run_headless_ticks(
    journal: Option<String>,
    symbol: Option<String>,
    timeframe: Option<String>,
    ticks: u64,
) -> anyhow::Result<()> {
    run_headless_ticks_with_options(
        journal,
        symbol,
        timeframe,
        ticks,
        RunFinalizeOptions::default(),
    )
}

pub fn run_headless_ticks_with_options(
    journal: Option<String>,
    symbol: Option<String>,
    timeframe: Option<String>,
    ticks: u64,
    finalize: RunFinalizeOptions,
) -> anyhow::Result<()> {
    apply_env_overrides(journal, symbol, timeframe);

    if finalize.flatten_at_end && finalize.drain_secs > 0 {
        println!(
            "WARN: tick-mode runner cannot do end-of-run flatten/drain yet; ignoring finalize request."
        );
    }

    let bus = Bus::new(4096);

    // Subscribe BEFORE running so we don't miss early events.
    let mut rx = bus.subscribe_events();

    // Run engine inline for N ticks (no sleep).
    hr_engine::run_sim_ticks(bus.clone(), ticks);

    // Drain any remaining events (best-effort).
    let mut events_seen: u64 = 0;
    let mut live = LiveRunState::default();

    loop {
        match rx.try_recv() {
            Ok(ev) => {
                events_seen += 1;
                live.observe(&ev);
            }
            Err(e) if is_empty_err(&e) => break,
            Err(e) if is_lagged_err(&e) => continue,
            Err(e) if is_closed_err(&e) => break,
            Err(_) => break,
        }
    }

    println!("hr-cli: done. ticks={} events_seen={}", ticks, events_seen);
    Ok(())
}