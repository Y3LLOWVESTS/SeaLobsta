// crates/hr-cli/src/commands/mod.rs

mod backtest;
mod capture;
mod paper;
mod report;
mod run;
mod summary;

use crate::args::{Cli, Command};

pub fn dispatch(cli: Cli) -> anyhow::Result<()> {
    match cli.cmd {
        Command::Run {
            journal,
            symbol,
            timeframe,
            secs,
            ticks,
        } => {
            if let Some(n) = ticks {
                run::run_headless_ticks(journal, symbol, timeframe, n)
            } else {
                run::run_headless(journal, symbol, timeframe, secs)
            }
        }

        Command::Paper {
            input,
            journal,
            append,
            symbol,
            timeframe,
            secs,
            ticks,
            post_ticks,
            max_ticks,
            snapshot_every_tick,
        } => paper::paper(
            input,
            journal,
            append,
            symbol,
            timeframe,
            secs,
            ticks,
            post_ticks,
            max_ticks,
            snapshot_every_tick,
        ),

        Command::Capture {
            journal,
            append,
            symbol,
            timeframe,
            secs,
            ticks,
        } => capture::capture(journal, append, symbol, timeframe, secs, ticks),

        Command::Backtest {
            input,
            output,
            post_ticks,
            max_ticks,
            snapshot_every_tick,
        } => backtest::backtest(input, output, post_ticks, max_ticks, snapshot_every_tick),

        Command::Summary { input } => summary::summary(input),
        Command::Report { input, blotter } => report::report(input, blotter),
    }
}