// crates/hr-store/src/schema.rs
//
// “Schema” here is our on-disk record format for the JSONL journal.
// SQLite comes later; JSONL gets us determinism immediately.

use hr_bus::EngineEvent;
use hr_core::Candle;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum JournalRecord {
    /// A single candle (usually base TF; can include others later).
    Candle(Candle),

    /// Any engine event we want to persist for replay/backtest.
    Event(EngineEvent),
}