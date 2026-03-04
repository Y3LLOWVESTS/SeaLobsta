// crates/hr-broker/src/errors.rs
//! Typed broker errors (venue-agnostic).
//!
//! The point is not to be perfect; it's to give exec/risk enough signal to decide
//! whether to retry, pause, or hard-stop without parsing strings.

use std::fmt;

/// High-level categories that callers can use for policy decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerErrorKind {
    /// Unknown / uncategorized.
    Unknown,
    /// Authentication or authorization failure.
    Auth,
    /// Venue says we are rate limited.
    RateLimited,
    /// Invalid order parameters (min size, precision, unsupported type, etc.).
    InvalidOrder,
    /// Not enough buying power / collateral.
    InsufficientFunds,
    /// Venue is down or unreachable.
    VenueDown,
    /// Transient network/timeout-ish failure.
    Transient,
}

#[derive(Debug, Clone)]
pub struct BrokerError {
    pub kind: BrokerErrorKind,
    pub message: String,
    /// Optional hint for when a retry might succeed.
    pub retry_after_ms: Option<u64>,
}

impl BrokerError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            kind: BrokerErrorKind::Unknown,
            message: msg.into(),
            retry_after_ms: None,
        }
    }

    pub fn with_kind(kind: BrokerErrorKind, msg: impl Into<String>) -> Self {
        Self {
            kind,
            message: msg.into(),
            retry_after_ms: None,
        }
    }

    pub fn rate_limited(msg: impl Into<String>, retry_after_ms: Option<u64>) -> Self {
        Self {
            kind: BrokerErrorKind::RateLimited,
            message: msg.into(),
            retry_after_ms,
        }
    }
}

impl fmt::Display for BrokerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.retry_after_ms {
            Some(ms) => write!(f, "{:?}: {} (retry_after={}ms)", self.kind, self.message, ms),
            None => write!(f, "{:?}: {}", self.kind, self.message),
        }
    }
}

impl std::error::Error for BrokerError {}