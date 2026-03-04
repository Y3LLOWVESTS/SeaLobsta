// crates/hr-core/src/market.rs
use crate::Timeframe;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candle {
    pub symbol: String,
    pub timeframe: Timeframe,
    /// Start timestamp of the candle bucket (epoch secs).
    pub ts_epoch_secs: u64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

impl Candle {
    pub fn is_sane(&self) -> bool {
        if self.open <= 0.0 || self.high <= 0.0 || self.low <= 0.0 || self.close <= 0.0 {
            return false;
        }
        if self.low > self.high {
            return false;
        }
        if self.open < self.low || self.open > self.high {
            return false;
        }
        if self.close < self.low || self.close > self.high {
            return false;
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    pub symbol: String,
    pub bid: f64,
    pub ask: f64,
    pub mark: f64,
    pub epoch_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketSnapshot {
    pub epoch_secs: u64,
    pub quotes: Vec<Quote>,
    pub candles: Vec<Candle>,
}