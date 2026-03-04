// crates/hr-bus/src/ringlog.rs
use hr_core::LogEntry;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Bounded, thread-safe ring buffer for recent log entries.
///
/// Why this exists:
/// - broadcast channels can drop messages when lagged
/// - GUI should be able to show "recent history" without unbounded growth
#[derive(Clone, Default)]
pub struct RingLog {
    inner: Arc<Mutex<VecDeque<LogEntry>>>,
    cap: usize,
}

impl RingLog {
    pub fn new(cap: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(VecDeque::with_capacity(cap.min(64)))),
            cap: cap.max(1),
        }
    }

    pub fn push(&self, entry: LogEntry) {
        let mut q = self.inner.lock().unwrap();
        q.push_front(entry);
        while q.len() > self.cap {
            q.pop_back();
        }
    }

    /// Snapshot in newest->oldest order.
    pub fn snapshot(&self) -> Vec<LogEntry> {
        let q = self.inner.lock().unwrap();
        q.iter().cloned().collect()
    }

    pub fn clear(&self) {
        let mut q = self.inner.lock().unwrap();
        q.clear();
    }

    pub fn len(&self) -> usize {
        let q = self.inner.lock().unwrap();
        q.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}