use hr_bus::{Bus, EngineCommand, EngineEvent};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const POSITION_EPS: f64 = 1e-9;
const WALL_RUN_BUS_CAP_DEFAULT: usize = 4_096;
const TICK_RUN_BUS_CAP_DEFAULT: usize = 65_536;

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

#[derive(Debug, Default, Clone, Copy)]
struct DrainStats {
    observed_events: u64,
    lagged_batches: u64,
    lagged_events: u64,
}

impl DrainStats {
    fn record_observed(&mut self) {
        self.observed_events = self.observed_events.saturating_add(1);
    }

    fn record_lagged(&mut self, lost: u64) {
        self.lagged_batches = self.lagged_batches.saturating_add(1);
        self.lagged_events = self.lagged_events.saturating_add(lost);
    }

    fn accounted_total(&self) -> u64 {
        self.observed_events.saturating_add(self.lagged_events)
    }

    fn had_lag(&self) -> bool {
        self.lagged_batches > 0 || self.lagged_events > 0
    }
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

fn parse_lagged_count(e: &impl std::fmt::Debug) -> u64 {
    let s = format!("{:?}", e);

    if let Some(idx) = s.find("Lagged(") {
        let rest = &s[idx + "Lagged(".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        return digits.parse::<u64>().unwrap_or(0);
    }

    0
}

fn env_usize(key: &str, default: usize) -> usize {
    match std::env::var(key) {
        Ok(v) => v.trim().parse::<usize>().unwrap_or(default),
        Err(_) => default,
    }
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

fn print_progress(prefix: &str, stats: &DrainStats) {
    if stats.had_lag() {
        println!(
            "{} observed_events={} lagged_events={} lagged_batches={} accounted_total={}",
            prefix,
            stats.observed_events,
            stats.lagged_events,
            stats.lagged_batches,
            stats.accounted_total()
        );
    } else {
        println!(
            "{} observed_events={} lagged_events=0 accounted_total={}",
            prefix,
            stats.observed_events,
            stats.accounted_total()
        );
    }
}

fn finalize_wall_clock_run(
    bus: &Bus,
    live: &mut LiveRunState,
    stats: &mut DrainStats,
    opts: RunFinalizeOptions,
    mut drain_once: impl FnMut(&mut LiveRunState, &mut DrainStats),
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
        drain_once(live, stats);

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
            print_progress(
                &format!(
                    "hr-cli: finalizing... open_pos={} open_orders={}",
                    live.open_position_count(),
                    live.open_order_count()
                ),
                stats,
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

    let bus_cap = env_usize("HOODRUNNER_WALL_RUN_BUS_CAP", WALL_RUN_BUS_CAP_DEFAULT);
    let bus = Bus::new(bus_cap);

    // Subscribe BEFORE spawning so we don't miss early events.
    let mut rx = bus.subscribe_events();

    hr_engine::spawn_sim_engine(bus.clone());

    let t0 = Instant::now();
    let dur = Duration::from_secs(secs);

    let mut stats = DrainStats::default();
    let mut last_print = Instant::now();
    let mut live = LiveRunState::default();

    let mut drain_once = |live: &mut LiveRunState, stats: &mut DrainStats| loop {
        match rx.try_recv() {
            Ok(ev) => {
                stats.record_observed();
                live.observe(&ev);
            }
            Err(e) if is_empty_err(&e) => break,
            Err(e) if is_lagged_err(&e) => {
                stats.record_lagged(parse_lagged_count(&e));
                continue;
            }
            Err(e) if is_closed_err(&e) => break,
            Err(_) => break,
        }
    };

    while t0.elapsed() < dur {
        drain_once(&mut live, &mut stats);

        if last_print.elapsed() >= Duration::from_secs(1) {
            print_progress("hr-cli: running...", &stats);
            last_print = Instant::now();
        }

        std::thread::sleep(Duration::from_millis(50));
    }

    let finalize_report =
        finalize_wall_clock_run(&bus, &mut live, &mut stats, finalize, &mut drain_once);

    let open_pos = live.open_position_count();
    let open_orders = live.open_order_count();

    if finalize_report.attempted {
        println!(
            "hr-cli: done. observed_events={} lagged_events={} lagged_batches={} accounted_total={} open_pos={} open_orders={} finalize_flat_and_drained={} finalize_timed_out={}",
            stats.observed_events,
            stats.lagged_events,
            stats.lagged_batches,
            stats.accounted_total(),
            open_pos,
            open_orders,
            if finalize_report.flat_and_drained {
                "yes"
            } else {
                "no"
            },
            if finalize_report.timed_out { "yes" } else { "no" }
        );
    } else {
        println!(
            "hr-cli: done. observed_events={} lagged_events={} lagged_batches={} accounted_total={} open_pos={} open_orders={}",
            stats.observed_events,
            stats.lagged_events,
            stats.lagged_batches,
            stats.accounted_total(),
            open_pos,
            open_orders
        );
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
            "NOTE: tick-mode runner cannot do end-of-run flatten/drain yet; running without finalize. Use wall-clock mode if you need official flat-at-end confirmation."
        );
    }

    let bus_cap = env_usize("HOODRUNNER_TICK_RUN_BUS_CAP", TICK_RUN_BUS_CAP_DEFAULT);
    let bus = Bus::new(bus_cap);

    // Subscribe BEFORE running so we don't miss early events.
    let mut rx = bus.subscribe_events();

    // Run engine inline for N ticks (no sleep).
    hr_engine::run_sim_ticks(bus.clone(), ticks);

    // Drain any remaining events (best-effort).
    let mut stats = DrainStats::default();
    let mut live = LiveRunState::default();

    loop {
        match rx.try_recv() {
            Ok(ev) => {
                stats.record_observed();
                live.observe(&ev);
            }
            Err(e) if is_empty_err(&e) => break,
            Err(e) if is_lagged_err(&e) => {
                stats.record_lagged(parse_lagged_count(&e));
                continue;
            }
            Err(e) if is_closed_err(&e) => break,
            Err(_) => break,
        }
    }

    println!(
        "hr-cli: done. ticks={} observed_events={} lagged_events={} lagged_batches={} accounted_total={} open_pos={} open_orders={} observer_bus_cap={}",
        ticks,
        stats.observed_events,
        stats.lagged_events,
        stats.lagged_batches,
        stats.accounted_total(),
        live.open_position_count(),
        live.open_order_count(),
        bus_cap
    );

    if stats.had_lag() {
        println!(
            "hr-cli: NOTE tick-mode observer lagged. Journal/report remain the source of truth for full artifact accounting."
        );
    }

    Ok(())
}