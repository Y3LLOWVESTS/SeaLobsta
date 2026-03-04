// crates/hr-engine/src/lib.rs

mod context;
mod engine;
mod health;
mod loops;
mod state;

pub use engine::{
    run_backtest_from_journal, run_sim_ticks, spawn_sim_engine, BacktestOptions, BacktestStats,
};