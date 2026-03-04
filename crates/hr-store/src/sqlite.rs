// crates/hr-store/src/sqlite.rs
//
// Placeholder: we’ll migrate from JSONL to SQLite when we want indexed queries,
// reports, and bigger datasets.

#[derive(Debug, Default)]
pub struct SqliteStore;

impl SqliteStore {
    pub fn new() -> Self {
        Self
    }
}