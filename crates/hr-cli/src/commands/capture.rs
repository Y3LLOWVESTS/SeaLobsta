// crates/hr-cli/src/commands/capture.rs

use crate::commands::run;
use std::path::Path;

pub fn capture(
    journal: String,
    append: bool,
    symbol: Option<String>,
    timeframe: Option<String>,
    secs: u64,
    ticks: Option<u64>,
) -> anyhow::Result<()> {
    if append {
        println!("hr-cli: capture -> {} (append)", journal);
    } else {
        println!("hr-cli: capture -> {} (truncate)", journal);
    }

    if let Some(parent) = Path::new(&journal).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    // JsonlJournal is append-only; default behavior should be: new capture == new file.
    if !append {
        let _ = std::fs::remove_file(&journal);
    }

    if let Some(n) = ticks {
        run::run_headless_ticks(Some(journal), symbol, timeframe, n)
    } else {
        run::run_headless(Some(journal), symbol, timeframe, secs)
    }
}