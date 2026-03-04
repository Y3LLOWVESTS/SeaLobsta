// crates/hr-broker/src/caps.rs
//! Broker capability surface.
//!
//! This lets higher layers (exec/strategy) stay venue-agnostic while still respecting
//! things like minimum sizes, supported order types, and replace semantics.

use hr_core::OrderType;

/// What a broker/venue supports.
/// Keep this deliberately small in v0.1; we can extend as real venues land.
#[derive(Debug, Clone)]
pub struct BrokerCaps {
    /// Which order types are accepted by this broker.
    pub supported_order_types: Vec<OrderType>,

    /// If true, `cancel_all(None)` is supported.
    pub supports_cancel_all: bool,

    /// If true, cancel/replace workflow is supported (order amend).
    pub supports_replace: bool,

    /// Minimum base-asset quantity per order (if applicable).
    pub min_qty: Option<f64>,

    /// Minimum notional (quote currency value) per order (if applicable).
    pub min_notional: Option<f64>,

    /// Quantity precision (decimal places).
    pub qty_precision: Option<u32>,

    /// Price precision (decimal places).
    pub price_precision: Option<u32>,
}

impl BrokerCaps {
    /// Reasonable defaults for SIM/paper trading.
    pub fn sim_default() -> Self {
        Self {
            supported_order_types: vec![OrderType::Market],
            supports_cancel_all: true,
            supports_replace: false,
            min_qty: Some(0.0001),
            min_notional: Some(1.0),
            qty_precision: Some(8),
            price_precision: Some(2),
        }
    }

    pub fn supports(&self, t: OrderType) -> bool {
        self.supported_order_types.iter().any(|x| *x == t)
    }
}