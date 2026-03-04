// crates/hr-cli/src/commands/run.rs

use hr_bus::Bus;
use std::time::{Duration, Instant};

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

/// Wall-clock headless runner (existing behavior).
pub fn run_headless(
    journal: Option<String>,
    symbol: Option<String>,
    timeframe: Option<String>,
    secs: u64,
) -> anyhow::Result<()> {
    if let Some(p) = journal {
        std::env::set_var("HOODRUNNER_JOURNAL", p);
    }
    if let Some(sym) = symbol {
        std::env::set_var("HOODRUNNER_FOCUS_SYMBOL", sym);
    }
    if let Some(tf) = timeframe {
        std::env::set_var("HOODRUNNER_FOCUS_TIMEFRAME", tf);
    }

    let bus = Bus::new(4096);

    // Subscribe BEFORE spawning so we don't miss early events.
    let mut rx = bus.subscribe_events();

    hr_engine::spawn_sim_engine(bus.clone());

    let t0 = Instant::now();
    let dur = Duration::from_secs(secs);

    let mut events_seen: u64 = 0;
    let mut last_print = Instant::now();

    while t0.elapsed() < dur {
        // Drain events (non-blocking)
        loop {
            match rx.try_recv() {
                Ok(_) => events_seen += 1,
                Err(e) if is_empty_err(&e) => break,
                Err(e) if is_lagged_err(&e) => continue,
                Err(e) if is_closed_err(&e) => break,
                Err(_) => break,
            }
        }

        if last_print.elapsed() >= Duration::from_secs(1) {
            println!("hr-cli: running... events_seen={}", events_seen);
            last_print = Instant::now();
        }

        std::thread::sleep(Duration::from_millis(50));
    }

    println!("hr-cli: done. events_seen={}", events_seen);
    Ok(())
}

/// NEW: fast deterministic runner (no wall-clock waiting).
pub fn run_headless_ticks(
    journal: Option<String>,
    symbol: Option<String>,
    timeframe: Option<String>,
    ticks: u64,
) -> anyhow::Result<()> {
    if let Some(p) = journal {
        std::env::set_var("HOODRUNNER_JOURNAL", p);
    }
    if let Some(sym) = symbol {
        std::env::set_var("HOODRUNNER_FOCUS_SYMBOL", sym);
    }
    if let Some(tf) = timeframe {
        std::env::set_var("HOODRUNNER_FOCUS_TIMEFRAME", tf);
    }

    let bus = Bus::new(4096);

    // Subscribe BEFORE running so we don't miss early events.
    let mut rx = bus.subscribe_events();

    // Run engine inline for N ticks (no sleep).
    hr_engine::run_sim_ticks(bus.clone(), ticks);

    // Drain any remaining events (best-effort).
    let mut events_seen: u64 = 0;
    loop {
        match rx.try_recv() {
            Ok(_) => events_seen += 1,
            Err(e) if is_empty_err(&e) => break,
            Err(e) if is_lagged_err(&e) => continue,
            Err(e) if is_closed_err(&e) => break,
            Err(_) => break,
        }
    }

    println!("hr-cli: done. ticks={} events_seen={}", ticks, events_seen);
    Ok(())
}