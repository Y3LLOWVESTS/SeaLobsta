// crates/hr-risk/src/lib.rs

//! hr-risk: policy boundary for "are we allowed to do it?"
//!
//! v0.2 goal: add real limits + kill-switch while staying pure/side-effect free.
//! Engine is responsible for applying side effects (cooldowns, pause, flatten, cancel-all, logs).

pub mod kill;
pub mod limits;
pub mod policy;
pub mod sizing;
pub mod verdict;

pub use kill::{KillDirective, KillMode};
pub use limits::{LimitsConfig, LimitsBreach, LimitsStatus};
pub use policy::{evaluate, RiskContext, RiskIntentKind};
pub use sizing::{SizingConfig, SizingDecision};
pub use verdict::Verdict;