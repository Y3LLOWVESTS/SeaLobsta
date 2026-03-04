/// hr-bus/src/events.rs

use hr_core::{
    ActionStatus, BotStatus, DecisionConfig, FillView, IntentStatus, LogEntry, OrderId, OrderSide,
    OrderType, OrderView, PatternTop, PositionStatus, SymbolStatus,
};
use serde::{Deserialize, Serialize};

/// Durable “order plan” record, keyed by `order_id`.
///
/// This exists specifically so report/backtest/replay can join:
/// - ExecPlanned(order_id)  <->  FillView(order_id)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecPlanView {
    pub epoch_secs: u64,
    pub order_id: OrderId,

    /// "entry" | "exit" | "flatten" (string to avoid hr-exec dependency in hr-bus)
    pub kind: String,

    pub side: OrderSide,
    pub order_type: OrderType,
    pub qty: f64,

    /// Optional hint extracted from exec_reason (e.g., "override" vs "legacy")
    pub qty_src: Option<String>,

    /// Reasons captured at placement time (operator-forensic value)
    pub intent_reason: String,
    pub risk_reason: String,
    pub exec_reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EngineEvent {
    BotStatus(BotStatus),

    // Config snapshot is an event so it journals + replays cleanly
    DecisionConfig(DecisionConfig),

    SymbolStatus(SymbolStatus),
    PatternDetail { symbol: String, detail: PatternTop },
    Position(PositionStatus),
    Intent(IntentStatus),
    Action(ActionStatus),

    /// NEW: durable per-order plan event (join key = order_id)
    ExecPlanned { symbol: String, plan: ExecPlanView },

    OrdersSnapshot { symbol: String, orders: Vec<OrderView> },
    FillsSnapshot { symbol: String, fills: Vec<FillView> },
    Log(LogEntry),
}