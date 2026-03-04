// crates/hr-strategy/src/lib.rs

pub mod intents;
pub mod regime_switch;
pub mod strategy;

pub use intents::{StrategyIntent, StrategyIntentKind};
pub use regime_switch::{BaselineStrategy, RegimeSwitchStrategy};
pub use strategy::{Strategy, StrategyContext};