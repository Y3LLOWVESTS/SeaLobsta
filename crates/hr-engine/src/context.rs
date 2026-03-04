

use hr_core::Timeframe;

#[derive(Clone, Debug)]
pub struct EngineFocus {
    pub symbol: String,
    pub timeframe: Timeframe,
}

pub fn parse_timeframe_label(s: &str) -> Option<Timeframe> {
    match s.trim() {
        "15s" => Some(Timeframe::S15),
        "1m" => Some(Timeframe::M1),
        "5m" => Some(Timeframe::M5),
        "15m" => Some(Timeframe::M15),
        "1h" => Some(Timeframe::H1),
        "4h" => Some(Timeframe::H4),
        "1d" => Some(Timeframe::D1),
        _ => None,
    }
}