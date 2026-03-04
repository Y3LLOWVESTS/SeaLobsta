mod app;
mod model;
mod tabs;
mod widgets;

use app::HoodRunnerApp;
use hr_bus::{Bus, EngineEvent};
use hr_core::{LogEntry, LogLevel};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn env_u64(k: &str) -> Option<u64> {
    std::env::var(k).ok().and_then(|s| s.trim().parse::<u64>().ok())
}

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

fn main() -> eframe::Result<()> {
    // If set, GUI runs in “Flight Recorder” mode (replay JSONL -> bus -> UiModel).
    let replay_path = std::env::var("HOODRUNNER_REPLAY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // Replay can be very bursty; use a bigger buffer.
    let bus_capacity = if replay_path.is_some() { 65_536 } else { 2_048 };
    let bus = Bus::new(bus_capacity);

    // If replaying: create a "start signal" so replay doesn't publish until the UI has subscribed.
    let mut replay_start_tx: Option<mpsc::Sender<()>> = None;

    if let Some(path) = replay_path.clone() {
        let sleep_ms = env_u64("HOODRUNNER_REPLAY_SLEEP_MS").unwrap_or(0);
        let progress_every = env_u64("HOODRUNNER_REPLAY_PROGRESS_EVERY").unwrap_or(5000);
        let max_records = env_u64("HOODRUNNER_REPLAY_MAX_RECORDS");

        publish_log(
            &bus,
            LogLevel::Info,
            format!(
                "REPLAY MODE enabled: path='{}' sleep_ms={} progress_every={} max_records={}",
                path,
                sleep_ms,
                progress_every,
                max_records
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "none".to_string())
            ),
        );

        // Preflight
        if !Path::new(&path).exists() {
            publish_log(
                &bus,
                LogLevel::Error,
                format!(
                    "REPLAY MODE error: replay file not found at path='{}'. UI will run but no events will replay.",
                    path
                ),
            );
        } else {
            let (tx, rx) = mpsc::channel::<()>();
            replay_start_tx = Some(tx);

            let opts = hr_store::ReplayOptions {
                sleep_ms,
                progress_every_records: progress_every,
                max_records,
            };

            // Spawn a gated replay producer.
            let bus_for_replay = bus.clone();
            std::thread::spawn(move || {
                // Wait until the UI is constructed (subscriber exists).
                let _ = rx.recv();
                // Now run replay (this emits its own start/progress/complete logs).
                let res = hr_store::replay_to_bus(path, &bus_for_replay, opts);

                // Also surface IO errors as logs (in case replay_to_bus failed early).
                if let Err(e) = &res {
                    publish_log(
                        &bus_for_replay,
                        LogLevel::Error,
                        format!("Replay: failed with IO error: {}", e),
                    );
                }
            });
        }
    } else {
        publish_log(&bus, LogLevel::Info, "SIM MODE enabled".to_string());
        hr_engine::spawn_sim_engine(bus.clone());
    }

    let native_options = eframe::NativeOptions::default();
    let title = if replay_path.is_some() {
        "SeaLobsta — Operator Console (REPLAY)"
    } else {
        "SeaLobsta — Operator Console (SIM)"
    };

    // Move things into the closure.
    let bus_for_ui = bus.clone();

    eframe::run_native(
        title,
        native_options,
        Box::new(move |cc| {
            // Construct the UI app (this is where UiModel should subscribe to the bus).
            let app = HoodRunnerApp::new(cc, bus_for_ui.clone());

            // Signal replay to start *after* UI is alive.
            if let Some(tx) = replay_start_tx.take() {
                let _ = tx.send(());
            }

            Box::new(app)
        }),
    )
}