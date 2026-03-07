// crates/hr-store/src/replay.rs

use crate::journal::read_jsonl;
use crate::schema::JournalRecord;
use hr_bus::{Bus, EngineEvent};
use hr_core::{LogEntry, LogLevel};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::from_secs(0))
        .as_secs()
}

fn publish_log(bus: &Bus, level: LogLevel, msg: impl Into<String>) {
    bus.publish_event(EngineEvent::Log(LogEntry {
        epoch_secs: now_epoch_secs(),
        level,
        symbol: None,
        message: msg.into(),
    }));
}

#[derive(Debug, Clone)]
pub struct ReplayOptions {
    /// Sleep between records to avoid receiver lag (0 = as fast as possible).
    pub sleep_ms: u64,
    /// Emit a progress log every N records (0 = disabled).
    pub progress_every_records: u64,
    /// Optional cap for huge journals.
    pub max_records: Option<u64>,
}

impl Default for ReplayOptions {
    fn default() -> Self {
        Self {
            sleep_ms: 0,
            progress_every_records: 5000,
            max_records: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReplayStats {
    pub records: u64,
    pub candle_records: u64,
    pub event_records: u64,
}

/// Stream a JSONL journal into the Bus:
/// - JournalRecord::Event(ev) => bus.publish_event(ev)
/// - JournalRecord::Candle(_) => counted (future: feed chart directly)
pub fn replay_to_bus(
    path: impl AsRef<Path>,
    bus: &Bus,
    opts: ReplayOptions,
) -> std::io::Result<ReplayStats> {
    let path_ref = path.as_ref();

    publish_log(
        bus,
        LogLevel::Info,
        format!(
            "Replay: starting path='{}' sleep_ms={} progress_every={} max_records={}",
            path_ref.display(),
            opts.sleep_ms,
            opts.progress_every_records,
            opts.max_records
                .map(|v| v.to_string())
                .unwrap_or_else(|| "none".to_string())
        ),
    );

    let mut stats = ReplayStats::default();

    let it = match read_jsonl(path_ref) {
        Ok(it) => it,
        Err(e) => {
            publish_log(
                bus,
                LogLevel::Error,
                format!(
                    "Replay: failed to open/read jsonl path='{}': {}",
                    path_ref.display(),
                    e
                ),
            );
            return Err(e);
        }
    };

    for rec in it {
        if let Some(max) = opts.max_records {
            if stats.records >= max {
                publish_log(
                    bus,
                    LogLevel::Info,
                    format!(
                        "Replay: max_records reached ({}), stopping early at records={}",
                        max, stats.records
                    ),
                );
                break;
            }
        }

        stats.records += 1;

        match rec {
            JournalRecord::Candle(_) => {
                stats.candle_records += 1;
            }
            JournalRecord::Event(ev) => {
                stats.event_records += 1;
                bus.publish_event(ev);
            }
        }

        if opts.progress_every_records > 0 && (stats.records % opts.progress_every_records == 0) {
            publish_log(
                bus,
                LogLevel::Trace,
                format!(
                    "Replay: progress records={} events={} candles={}",
                    stats.records, stats.event_records, stats.candle_records
                ),
            );
        }

        if opts.sleep_ms > 0 {
            std::thread::sleep(Duration::from_millis(opts.sleep_ms));
        }
    }

    publish_log(
        bus,
        LogLevel::Info,
        format!(
            "Replay: complete records={} events={} candles={}",
            stats.records, stats.event_records, stats.candle_records
        ),
    );

    Ok(stats)
}

/// Convenience: spawn replay on a background thread.
pub fn spawn_replay_to_bus(
    path: impl Into<PathBuf>,
    bus: Bus,
    opts: ReplayOptions,
) -> std::thread::JoinHandle<std::io::Result<ReplayStats>> {
    let path = path.into();
    std::thread::spawn(move || replay_to_bus(path, &bus, opts))
}

/// Old helper kept for compatibility (loads into memory).
pub fn replay_records(path: impl AsRef<Path>) -> std::io::Result<Vec<JournalRecord>> {
    let it = read_jsonl(path)?;
    Ok(it.collect())
}