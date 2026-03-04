// crates/hr-broker/src/types.rs

use hr_core::{OrderId, OrderSide, OrderStatus, OrderType, OrderView};

/// SIM open order entry used by the paper broker + engine snapshots.
///
/// IMPORTANT: This must remain compatible with hr-broker-paper, which expects:
/// - `view: OrderView`
/// - `fill_in_ticks: u8`
#[derive(Debug, Clone)]
pub struct SimOpenOrder {
    pub view: OrderView,
    pub fill_in_ticks: u8,
}

/// Broker result type
pub type BrokerResult<T> = Result<T, super::errors::BrokerError>;

#[derive(Debug, Clone)]
pub struct BrokerOrderRequest {
    pub symbol: String,
    pub side: OrderSide,
    pub qty: f64,
    pub order_type: OrderType,
    pub limit_price: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct BrokerOrderResponse {
    pub order: OrderView,
}

// Convenience helpers
impl SimOpenOrder {
    pub fn id(&self) -> OrderId {
        self.view.id
    }

    pub fn status(&self) -> OrderStatus {
        self.view.status
    }
}