use anyhow::{bail, Context};
use hr_bus::Bus;
use hr_engine::{BacktestOptions, BacktestStats};
use hr_store::schema::JournalRecord;
use std::path::Path;

use crate::commands::run;

const SNAPSHOT_ENV: &str = "HOODRUNNER_SNAPSHOT_EVERY_TICK";
const PAPER_FINALIZE_ENV: &str = "HOODRUNNER_PAPER_FINALIZE";
const PAPER_DRAIN_SECS_ENV: &str = "HOODRUNNER_PAPER_DRAIN_SECS";

struct EnvGuard {
    key: &'static str,
    old: Option<String>,
}

impl EnvGuard {
    fn set_or_unset(key: &'static str, value: Option<&str>) -> Self {
        let old = std::env::var(key).ok();

        match value {
            Some(v) => std::env::set_var(key, v),
            None => std::env::remove_var(key),
        }

        Self { key, old }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        if let Some(v) = self.old.as_ref() {
            std::env::set_var(self.key, v);
        } else {
            std::env::remove_var(self.key);
        }
    }
}

fn env_bool(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(v) => match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

fn env_u64(key: &str, default: u64) -> u64 {
    match std::env::var(key) {
        Ok(v) => v.trim().parse::<u64>().unwrap_or(default),
        Err(_) => default,
    }
}

fn default_paper_output_from_input(input: &str) -> String {
    let s = input.trim();
    if let Some(stripped) = s.strip_suffix(".jsonl") {
        format!("{stripped}.paper.jsonl")
    } else {
        format!("{s}.paper.jsonl")
    }
}

fn preflight_candle_range(input: &str) -> anyhow::Result<(u64, Option<u64>, Option<u64>)> {
    let it = hr_store::read_jsonl(input).with_context(|| format!("open input journal: {input}"))?;

    let mut candle_records: u64 = 0;
    let mut first_ts: Option<u64> = None;
    let mut last_ts: Option<u64> = None;

    for r in it {
        if let JournalRecord::Candle(c) = r {
            candle_records += 1;
            first_ts = Some(first_ts.map(|v| v.min(c.ts_epoch_secs)).unwrap_or(c.ts_epoch_secs));
            last_ts = Some(last_ts.map(|v| v.max(c.ts_epoch_secs)).unwrap_or(c.ts_epoch_secs));
        }
    }

    Ok((candle_records, first_ts, last_ts))
}

fn ensure_parent_dir(path: &str) -> anyhow::Result<()> {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn paper(
    input: Option<String>,
    journal: Option<String>,
    append: bool,
    symbol: Option<String>,
    timeframe: Option<String>,
    secs: u64,
    ticks: Option<u64>,
    post_ticks: u64,
    max_ticks: Option<u64>,
    snapshot_every_tick: bool,
) -> anyhow::Result<()> {
    // ----------------------------------------
    // Replay-driven paper (input journal feed)
    // ----------------------------------------
    if let Some(input) = input {
        let out = journal.unwrap_or_else(|| default_paper_output_from_input(&input));

        if append {
            println!("WARN: --append is ignored in replay-driven paper mode.");
        }

        if Path::new(&input) == Path::new(&out) {
            bail!("Paper(replay) output journal must differ from input journal.");
        }

        let (candles, first_ts, last_ts) = preflight_candle_range(&input)?;
        if candles == 0 {
            bail!("Paper(replay) input contains 0 Candle records: {input}");
        }

        let mut max_ticks = max_ticks;
        let mut snapshot_every_tick = snapshot_every_tick;

        if let (Some(a), Some(b)) = (first_ts, last_ts) {
            let predicted_ticks = b
                .saturating_sub(a)
                .saturating_add(1)
                .saturating_add(post_ticks);

            // Same disk-protection logic as backtest.
            if predicted_ticks > 200_000 {
                println!(
                    "WARN: input candle_ts span is large ({} .. {}), predicted_ticks≈{}",
                    a, b, predicted_ticks
                );
                println!("WARN: this usually means the journal was appended across multiple sessions.");
                println!("WARN: recommended: re-capture without --append (or delete the input file first).");

                if max_ticks.is_none() {
                    max_ticks = Some(50_000);
                    println!("WARN: --max-ticks not set; auto-capping to 50_000 to protect disk.");
                }

                if snapshot_every_tick {
                    snapshot_every_tick = false;
                    println!("WARN: snapshot_every_tick=true would generate a huge output journal; auto-disabling snapshots-every-tick.");
                }
            }
        }

        ensure_parent_dir(&out)?;

        // Ensure the output journal is clean (JsonlJournal is append-only).
        let _ = std::fs::remove_file(&out);

        let _snapshot_env = if snapshot_every_tick {
            EnvGuard::set_or_unset(SNAPSHOT_ENV, Some("1"))
        } else {
            EnvGuard::set_or_unset(SNAPSHOT_ENV, None)
        };

        // Large bus buffer: replay/backtest can be bursty.
        let bus = Bus::new(16_384);
        let mut _rx = bus.subscribe_events();

        let opts = BacktestOptions { post_ticks, max_ticks };

        let stats: BacktestStats = hr_engine::run_backtest_from_journal(
            bus.clone(),
            &input,
            Some(std::path::PathBuf::from(&out)),
            opts,
        )?;

        println!("Paper run complete (replay-driven).");
        println!("  input:  {}", input);
        println!("  output: {}", out);
        println!("  ticks:  {}", stats.ticks);
        println!("  candles: {}", stats.candle_records);
        if let (Some(a), Some(b)) = (stats.first_candle_ts, stats.last_candle_ts) {
            println!("  candle_ts: {} .. {}", a, b);
        }

        println!();
        println!("Next:");
        println!("  cargo run -p hr-cli -- report --input {}", out);
        println!("  HOODRUNNER_REPLAY={} cargo run -p hr-gui", out);
        return Ok(());
    }

    // ----------------------------------------
    // Synthetic paper (SIM feed, paper journal)
    // ----------------------------------------
    let Some(journal) = journal else {
        bail!("Paper(synthetic) requires --journal (output path).");
    };

    ensure_parent_dir(&journal)?;

    if append {
        println!("hr-cli: paper(synth) -> {} (append)", journal);
    } else {
        println!("hr-cli: paper(synth) -> {} (truncate)", journal);
        let _ = std::fs::remove_file(&journal);
    }

    let _snapshot_env = if snapshot_every_tick {
        EnvGuard::set_or_unset(SNAPSHOT_ENV, Some("1"))
    } else {
        EnvGuard::set_or_unset(SNAPSHOT_ENV, None)
    };

    let finalize_opts = run::RunFinalizeOptions {
        flatten_at_end: env_bool(PAPER_FINALIZE_ENV, true),
        drain_secs: env_u64(PAPER_DRAIN_SECS_ENV, 12),
    };

    println!(
        "hr-cli: paper(synth) finalize_at_end={} drain_secs={}",
        finalize_opts.flatten_at_end, finalize_opts.drain_secs
    );

    // Reuse the existing headless runner, but ensure we always journal.
    if let Some(n) = ticks {
        run::run_headless_ticks_with_options(
            Some(journal.clone()),
            symbol,
            timeframe,
            n,
            finalize_opts,
        )?;
        println!(
            "Paper run complete (synthetic, ticks={}, snapshot_every_tick={}).",
            n, snapshot_every_tick
        );
    } else {
        run::run_headless_with_options(
            Some(journal.clone()),
            symbol,
            timeframe,
            secs,
            finalize_opts,
        )?;
        println!(
            "Paper run complete (synthetic, secs={}, snapshot_every_tick={}).",
            secs, snapshot_every_tick
        );
    }

    println!();
    println!("Next:");
    println!("  cargo run -p hr-cli -- report --input {}", journal);
    println!("  HOODRUNNER_REPLAY={} cargo run -p hr-gui", journal);

    Ok(())
}