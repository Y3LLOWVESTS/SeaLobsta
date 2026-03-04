// crates/hr-broker/src/broker.rs

use crate::caps::BrokerCaps;
use crate::errors::BrokerError;
use crate::types::{BrokerOrderRequest, BrokerOrderResponse, BrokerResult};

pub trait Broker {
    /// Capability surface for this broker.
    ///
    /// Default is SIM-like capabilities; real venues should override.
    fn caps(&self) -> BrokerCaps {
        BrokerCaps::sim_default()
    }

    /// Place an order (v0.1 uses market only).
    fn place_order(&mut self, req: BrokerOrderRequest) -> BrokerResult<BrokerOrderResponse>;

    /// Cancel all open orders (symbol optional).
    fn cancel_all(&mut self, symbol: Option<&str>) -> BrokerResult<usize>;
}

// kept for compatibility with older imports in the workspace
pub type BrokerErrorCompat = BrokerError;