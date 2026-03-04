///hr-bus/src/commands.rs

use hr_core::DecisionConfig;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EngineCommand {
    SetEntriesDisabled(bool),
    ArmCancelAll(bool),
    ArmFlatten(bool),
    PauseForSecs(u64),
    ClearPause,
    SelectSymbol(String),
    SelectTimeframe(String), // keep string to avoid tight coupling early; GUI can map

    // NEW: operator editable decision config
    SetDecisionConfig(DecisionConfig),
}