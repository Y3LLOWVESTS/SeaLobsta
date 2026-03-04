// crates/hr-risk/src/kill.rs

/// Kill behavior mode. (More modes can be added later.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillMode {
    /// Disable entries + cancel-all + flatten focus symbol + pause.
    FullStop,
}

#[derive(Debug, Clone)]
pub struct KillDirective {
    pub mode: KillMode,
    pub pause_secs: u64,
    pub reason: String,
}

impl KillDirective {
    pub fn full_stop(pause_secs: u64, reason: impl Into<String>) -> Self {
        Self {
            mode: KillMode::FullStop,
            pause_secs,
            reason: reason.into(),
        }
    }
}