// crates/hr-cli/src/args.rs

use clap::{Parser, Subcommand};

fn parse_boolish(s: &str) -> Result<bool, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(format!(
            "invalid boolean value '{other}' (expected one of: 1, 0, true, false, yes, no, on, off)"
        )),
    }
}

#[derive(Parser, Debug)]
#[command(name = "hr-cli")]
#[command(about = "HoodRunner CLI (SIM/PAPER/BACKTEST) — no API keys required for journal/replay MVP")]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Run the engine headlessly (SIM only for now).
    Run {
        /// Optional journal output path (JSONL). If set, we export HOODRUNNER_JOURNAL for the engine.
        #[arg(long)]
        journal: Option<String>,

        /// Focus symbol (e.g. BTC-USD). If set, exported as HOODRUNNER_FOCUS_SYMBOL.
        #[arg(long)]
        symbol: Option<String>,

        /// Focus timeframe label (e.g. 15s, 1m, 5m). If set, exported as HOODRUNNER_FOCUS_TIMEFRAME.
        #[arg(long)]
        timeframe: Option<String>,

        /// How many seconds to run before exiting (wall-clock mode).
        #[arg(long, default_value = "30", conflicts_with = "ticks")]
        secs: u64,

        /// Run for an exact number of engine ticks (fast, deterministic; no wall-clock wait).
        #[arg(long)]
        ticks: Option<u64>,
    },

    /// Paper mode runner:
    /// - Synthetic paper (default): runs the SIM engine headlessly but writes a paper journal you can report/replay.
    /// - Replay-driven paper: if --input is provided, we run the candle-driven backtest engine and write a paper journal.
    Paper {
        /// OPTIONAL: Replay-driven feed input journal (JSONL containing Candle records).
        /// If set, paper mode becomes candle-driven (deterministic) and ignores secs/ticks.
        #[arg(long)]
        input: Option<String>,

        /// Output journal JSONL for the paper run.
        /// - For synthetic paper: this should be set (otherwise the run has nothing to report/replay).
        /// - For replay paper: defaults to "<input>.paper.jsonl" if not set.
        #[arg(long)]
        journal: Option<String>,

        /// Append to an existing journal instead of truncating it first (synthetic mode only).
        #[arg(long, default_value = "false")]
        append: bool,

        /// Focus symbol (e.g. BTC-USD). Synthetic mode only.
        #[arg(long)]
        symbol: Option<String>,

        /// Focus timeframe label (e.g. 15s, 1m, 5m). Synthetic mode only.
        #[arg(long)]
        timeframe: Option<String>,

        /// How many seconds to run before exiting (wall-clock mode). Synthetic mode only.
        #[arg(long, default_value = "60", conflicts_with = "ticks")]
        secs: u64,

        /// Run for an exact number of engine ticks (fast, deterministic; no wall-clock wait). Synthetic mode only.
        #[arg(long)]
        ticks: Option<u64>,

        // ---- replay-driven knobs (only used when --input is set) ----

        /// Extra ticks to run after the last candle timestamp (lets open orders fill). Replay mode only.
        #[arg(long, default_value = "60")]
        post_ticks: u64,

        /// Optional hard cap on total ticks processed (handy for huge journals). Replay mode only.
        #[arg(long)]
        max_ticks: Option<u64>,

        /// Force snapshots every tick in the output journal (best for GUI replay).
        /// Accepts 1/0, true/false, yes/no, on/off.
        #[arg(long, default_value_t = true, value_parser = parse_boolish)]
        snapshot_every_tick: bool,
    },

    /// Capture a session into a journal (alias for run with a required journal).
    Capture {
        #[arg(long)]
        journal: String,

        /// Append to an existing journal instead of truncating it first.
        /// NOTE: the JSONL journal is append-only, so capturing repeatedly to the same path will
        /// otherwise produce multi-session files (and can explode backtest size).
        #[arg(long, default_value = "false")]
        append: bool,

        /// Focus symbol for the capture (e.g. BTC-USD).
        #[arg(long)]
        symbol: Option<String>,

        /// Focus timeframe label for the capture (e.g. 5m).
        #[arg(long)]
        timeframe: Option<String>,

        /// How many seconds to run before exiting (wall-clock mode).
        #[arg(long, default_value = "60", conflicts_with = "ticks")]
        secs: u64,

        /// Run for an exact number of engine ticks (fast, deterministic; no wall-clock wait).
        #[arg(long)]
        ticks: Option<u64>,
    },

    /// TRUE backtest: recompute from recorded candles and produce a new journal.
    Backtest {
        /// Input journal JSONL (from `capture` or GUI journaling).
        #[arg(long)]
        input: String,

        /// Output journal JSONL (defaults to "<input>.bt.jsonl").
        #[arg(long)]
        output: Option<String>,

        /// Extra ticks to run after the last candle timestamp (lets open orders fill).
        #[arg(long, default_value = "60")]
        post_ticks: u64,

        /// Optional hard cap on total ticks processed (handy for huge journals).
        #[arg(long)]
        max_ticks: Option<u64>,

        /// Force snapshots every tick in the output journal (best for GUI replay).
        /// Accepts 1/0, true/false, yes/no, on/off.
        #[arg(long, default_value_t = true, value_parser = parse_boolish)]
        snapshot_every_tick: bool,
    },

    Summary {
        #[arg(long)]
        input: String,
    },

    Report {
        #[arg(long)]
        input: String,

        #[arg(long, default_value = "true")]
        blotter: bool,
    },
}