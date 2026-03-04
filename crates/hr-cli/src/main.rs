// crates/hr-cli/src/main.rs

mod args;
mod commands;
mod output;

use args::Cli;
use clap::Parser;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    commands::dispatch(cli)
}