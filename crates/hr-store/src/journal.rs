// crates/hr-store/src/journal.rs

use crate::schema::JournalRecord;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

/// Append-only JSONL journal:
/// - one JSON object per line (JournalRecord)
/// - durable enough for replay/backtest MVP
///
/// NOTE: requires `serde_json` in deps.
pub struct JsonlJournal {
    path: PathBuf,
    w: BufWriter<File>,
}

impl JsonlJournal {
    pub fn open(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .open(&path)?;

        Ok(Self {
            path,
            w: BufWriter::new(f),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append(&mut self, rec: &JournalRecord) -> std::io::Result<()> {
        let line = serde_json::to_string(rec)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
        self.w.write_all(line.as_bytes())?;
        self.w.write_all(b"\n")?;
        Ok(())
    }

    pub fn flush(&mut self) -> std::io::Result<()> {
        self.w.flush()
    }

    /// Flush userspace buffers and ask the OS to sync file data.
    ///
    /// We only use this on snapshot flushes, not for every tiny append, so replay/report
    /// truth gets stronger without paying the cost on every single record.
    pub fn flush_and_sync(&mut self) -> std::io::Result<()> {
        self.w.flush()?;
        self.w.get_ref().sync_data()
    }
}

impl Drop for JsonlJournal {
    fn drop(&mut self) {
        let _ = self.w.flush();
        let _ = self.w.get_ref().sync_data();
    }
}

/// Streaming JSONL reader (does NOT load whole file into memory).
///
/// Behavior:
/// - trims whitespace
/// - skips empty lines
/// - ignores malformed JSON lines (robust over strict)
pub struct JsonlReader {
    r: BufReader<File>,
    buf: String,
    done: bool,
}

impl JsonlReader {
    pub fn open(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let f = File::open(path)?;
        Ok(Self {
            r: BufReader::new(f),
            buf: String::new(),
            done: false,
        })
    }
}

impl Iterator for JsonlReader {
    type Item = JournalRecord;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }

        loop {
            self.buf.clear();

            match self.r.read_line(&mut self.buf) {
                Ok(0) => {
                    self.done = true;
                    return None;
                }
                Ok(_) => {
                    let line = self.buf.trim();
                    if line.is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<JournalRecord>(line) {
                        Ok(rec) => return Some(rec),
                        Err(_) => {
                            // Ignore malformed lines rather than killing replay.
                            continue;
                        }
                    }
                }
                Err(_) => {
                    self.done = true;
                    return None;
                }
            }
        }
    }
}

/// Read JSONL back as a streaming iterator of JournalRecord.
pub fn read_jsonl(path: impl AsRef<Path>) -> std::io::Result<JsonlReader> {
    JsonlReader::open(path)
}