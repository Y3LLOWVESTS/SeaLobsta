// crates/hr-engine/src/context.rs

use hr_core::Timeframe;

#[derive(Clone, Debug)]
pub struct EngineFocus {
    pub symbol: String,
    pub timeframe: Timeframe,
}

pub fn parse_timeframe_label(s: &str) -> Option<Timeframe> {
    match s.trim().to_ascii_lowercase().as_str() {
        "15s" | "s15" => Some(Timeframe::S15),
        "1m" | "m1" => Some(Timeframe::M1),
        "5m" | "m5" => Some(Timeframe::M5),
        "15m" | "m15" => Some(Timeframe::M15),
        "1h" | "h1" => Some(Timeframe::H1),
        "4h" | "h4" => Some(Timeframe::H4),
        "1d" | "d1" => Some(Timeframe::D1),
        _ => None,
    }
}