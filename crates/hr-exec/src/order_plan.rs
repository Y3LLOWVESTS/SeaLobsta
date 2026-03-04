// crates/hr-exec/src/order_plan.rs

use hr_core::{OrderSide, OrderType, Quote};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlannedOrderKind {
    Entry,
    Exit,
    Flatten,
}

#[derive(Debug, Clone)]
pub struct PlannedOrder {
    pub kind: PlannedOrderKind,
    pub symbol: String,
    pub side: OrderSide,
    pub order_type: OrderType,
    pub qty: f64,
    pub limit_price: Option<f64>, // v0.1: unused (market-only)
}

#[derive(Debug, Clone)]
pub struct OrderPlan {
    pub symbol: String,
    pub kind: PlannedOrderKind,
    pub orders: Vec<PlannedOrder>,

    /// What exec decided, for logging/GUI truth surface.
    pub exec_reason: String,

    /// Snapshot used by exec gating (helps later debugging).
    pub quote: Option<Quote>,
}

impl OrderPlan {
    pub fn market(symbol: &str, kind: PlannedOrderKind, side: OrderSide, qty: f64, why: String, quote: Option<Quote>) -> Self {
        Self {
            symbol: symbol.to_string(),
            kind,
            orders: vec![PlannedOrder {
                kind,
                symbol: symbol.to_string(),
                side,
                order_type: OrderType::Market,
                qty,
                limit_price: None,
            }],
            exec_reason: why,
            quote,
        }
    }
}