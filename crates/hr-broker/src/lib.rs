// crates/hr-broker/src/lib.rs

//! hr-broker: broker abstraction boundary.
//!
//! v0.1: paper broker (SIM) only.
//! Later: robinhood + solana adapters behind feature gates.

pub mod broker;
pub mod caps;
pub mod errors;
pub mod types;

pub use broker::Broker;
pub use caps::BrokerCaps;
pub use errors::{BrokerError, BrokerErrorKind};
pub use types::{BrokerOrderRequest, BrokerOrderResponse, BrokerResult, SimOpenOrder};