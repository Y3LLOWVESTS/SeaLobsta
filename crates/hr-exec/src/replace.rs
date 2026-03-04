// crates/hr-exec/src/replace.rs

/// Cancel/replace policy for limit orders (future).
///
/// v0.1: stubbed but typed, so engine can keep a stable call surface.
#[derive(Debug, Clone)]
pub struct ReplacePolicy {
    /// If a limit order is still open after this many seconds, replace/cancel.
    pub replace_after_secs: u64,

    /// If mark drifts by more than this many bps away from our limit, replace.
    pub drift_bps: f64,
}

impl Default for ReplacePolicy {
    fn default() -> Self {
        Self {
            replace_after_secs: 30,
            drift_bps: 25.0,
        }
    }
}