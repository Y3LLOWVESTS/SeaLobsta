// crates/hr-exec/src/lib.rs

//! hr-exec: execution policy boundary (“how we execute safely”).
//!
//! v0.1 goals (no-keys, SIM-friendly):
//! - convert an approved intent into an executable OrderPlan
//! - enforce basic preflight gates (spread, slippage proxy, no stacking)
//! - keep the engine thin: approved intent -> build_plan -> broker
//!
//! Later:
//! - limit orders, cancel/replace, venue caps, per-symbol filters

pub mod order_plan;
pub mod policy;
pub mod replace;
pub mod slippage;
pub mod spread;

pub use order_plan::{OrderPlan, PlannedOrder, PlannedOrderKind};
pub use policy::{
    build_plan, ExecContext, ExecIntent, ExecIntentKind, ExecReject, ExecSettings,
};