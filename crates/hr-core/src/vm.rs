// crates/hr-core/src/vm.rs
use crate::Timeframe;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Sim,
    Paper,
    Live,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Sim => "SIM",
            Mode::Paper => "PAPER",
            Mode::Live => "LIVE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BotState {
    Idle,
    Watching,
    Entering,
    Managing,
    Exiting,
    Cooldown,
    Paused,
}

impl BotState {
    pub fn label(self) -> &'static str {
        match self {
            BotState::Idle => "Idle",
            BotState::Watching => "Watching",
            BotState::Entering => "Entering",
            BotState::Managing => "Managing",
            BotState::Exiting => "Exiting",
            BotState::Cooldown => "Cooldown",
            BotState::Paused => "Paused",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Health {
    Ok,
    Stale,
    Error,
}

impl Health {
    pub fn label(self) -> &'static str {
        match self {
            Health::Ok => "Data OK",
            Health::Stale => "Stale",
            Health::Error => "Error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Regime {
    TrendingUp,
    TrendingDown,
    Ranging,
    Volatile,
}

impl Regime {
    pub fn label(self) -> &'static str {
        match self {
            Regime::TrendingUp => "Trending Up",
            Regime::TrendingDown => "Trending Down",
            Regime::Ranging => "Ranging",
            Regime::Volatile => "Volatile",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bias {
    Bullish,
    Bearish,
    Neutral,
}

impl Bias {
    pub fn label(self) -> &'static str {
        match self {
            Bias::Bullish => "Bullish",
            Bias::Bearish => "Bearish",
            Bias::Neutral => "Neutral",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhyPoint {
    pub short: String,
    pub detail: String,
    pub weight: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatternOverlayKind {
    Level,
    Target,
    Invalidation,
    Guide,
}

impl PatternOverlayKind {
    pub fn label(self) -> &'static str {
        match self {
            PatternOverlayKind::Level => "LEVEL",
            PatternOverlayKind::Target => "TGT",
            PatternOverlayKind::Invalidation => "INV",
            PatternOverlayKind::Guide => "GUIDE",
        }
    }
}

/// Structured overlay payload for chart annotation.
///
/// Back-compat note:
/// - The `HLine { kind, label, price }` variant matches the legacy overlay object shape
///   that existed before v0.2 overlays (so old journals still deserialize).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PatternOverlay {
    /// Horizontal line (support/resistance, target, invalidation, etc).
    HLine {
        kind: PatternOverlayKind,
        label: String,
        price: f64,
    },

    /// Line segment between two anchor points in time.
    Segment {
        kind: PatternOverlayKind,
        label: String,
        t0: u64,
        p0: f64,
        t1: u64,
        p1: f64,
    },

    /// Price band (rectangle) over a time window.
    Zone {
        kind: PatternOverlayKind,
        label: String,
        t0: u64,
        t1: u64,
        lo: f64,
        hi: f64,
    },

    /// Expanding or contracting projection cone.
    ///
    /// Semantics:
    /// - starts at a single anchor point `(t0, p0)`
    /// - ends at a future price band `[lo1 .. hi1]` at `t1`
    /// - useful for "target range" visualization and trade-quality gating
    Cone {
        kind: PatternOverlayKind,
        label: String,
        t0: u64,
        p0: f64,
        t1: u64,
        lo1: f64,
        hi1: f64,
    },
}

impl PatternOverlay {
    #[inline]
    pub fn hline(kind: PatternOverlayKind, label: impl Into<String>, price: f64) -> Self {
        PatternOverlay::HLine {
            kind,
            label: label.into(),
            price,
        }
    }

    #[inline]
    pub fn segment(
        kind: PatternOverlayKind,
        label: impl Into<String>,
        t0: u64,
        p0: f64,
        t1: u64,
        p1: f64,
    ) -> Self {
        PatternOverlay::Segment {
            kind,
            label: label.into(),
            t0,
            p0,
            t1,
            p1,
        }
    }

    #[inline]
    pub fn zone(
        kind: PatternOverlayKind,
        label: impl Into<String>,
        t0: u64,
        t1: u64,
        lo: f64,
        hi: f64,
    ) -> Self {
        PatternOverlay::Zone {
            kind,
            label: label.into(),
            t0,
            t1,
            lo,
            hi,
        }
    }

    #[inline]
    pub fn cone(
        kind: PatternOverlayKind,
        label: impl Into<String>,
        t0: u64,
        p0: f64,
        t1: u64,
        lo1: f64,
        hi1: f64,
    ) -> Self {
        PatternOverlay::Cone {
            kind,
            label: label.into(),
            t0,
            p0,
            t1,
            lo1,
            hi1,
        }
    }

    #[inline]
    pub fn kind(&self) -> PatternOverlayKind {
        match self {
            PatternOverlay::HLine { kind, .. } => *kind,
            PatternOverlay::Segment { kind, .. } => *kind,
            PatternOverlay::Zone { kind, .. } => *kind,
            PatternOverlay::Cone { kind, .. } => *kind,
        }
    }

    #[inline]
    pub fn label(&self) -> &str {
        match self {
            PatternOverlay::HLine { label, .. } => label,
            PatternOverlay::Segment { label, .. } => label,
            PatternOverlay::Zone { label, .. } => label,
            PatternOverlay::Cone { label, .. } => label,
        }
    }

    /// Representative price used for de-duping / quick display.
    #[inline]
    pub fn rep_price(&self) -> f64 {
        match self {
            PatternOverlay::HLine { price, .. } => *price,
            PatternOverlay::Segment { p0, p1, .. } => (p0 + p1) * 0.5,
            PatternOverlay::Zone { lo, hi, .. } => (lo + hi) * 0.5,
            PatternOverlay::Cone { p0, lo1, hi1, .. } => (*p0 + *lo1 + *hi1) / 3.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatternTop {
    pub name: String,
    pub timeframe: Timeframe,
    pub bias: Bias,
    pub confidence: f32,
    pub invalidation_hint: Option<String>,
    pub target_hint: Option<String>,
    #[serde(default)]
    pub overlays: Vec<PatternOverlay>,

    pub why: Vec<WhyPoint>,
}

impl PatternTop {
    pub fn target_cone(&self) -> Option<(f64, f64, f64)> {
        self.overlays.iter().find_map(|ov| match ov {
            PatternOverlay::Cone {
                kind: PatternOverlayKind::Target,
                p0,
                lo1,
                hi1,
                ..
            } => Some((*p0, *lo1, *hi1)),
            _ => None,
        })
    }

    pub fn target_cone_center_upside_pct(&self) -> Option<f64> {
        let (p0, lo1, hi1) = self.target_cone()?;
        let base = p0.abs().max(1e-9);
        let center = (lo1 + hi1) * 0.5;
        Some((center - p0) / base)
    }

    pub fn target_cone_best_upside_pct(&self) -> Option<f64> {
        let (p0, lo1, hi1) = self.target_cone()?;
        let base = p0.abs().max(1e-9);
        let best = lo1.max(hi1);
        Some((best - p0) / base)
    }

    pub fn target_cone_width_ratio(&self) -> Option<f64> {
        let (p0, lo1, hi1) = self.target_cone()?;
        let center_upside = ((lo1 + hi1) * 0.5) - p0;
        if center_upside.abs() < 1e-9 {
            return None;
        }
        Some((hi1 - lo1).abs() / center_upside.abs().max(1e-9))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotStatus {
    pub mode: Mode,
    pub state: BotState,
    pub health: Health,
    pub uptime_secs: u64,

    pub entries_disabled: bool,
    pub cancel_all_armed: bool,
    pub flatten_armed: bool,
    pub pause_until_epoch_secs: Option<u64>,

    // Cooldown UX (focus symbol)
    pub cooldown_symbol: Option<String>,
    pub cooldown_remaining_secs: Option<u64>,

    // Day PnL for operator header (account equity based)
    pub day_pnl_abs: Option<f64>, // dollars
    pub day_pnl_pct: Option<f64>, // percent
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolStatus {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub regime: Regime,
    pub top_pattern: String,
    pub bias: Bias,
    pub confidence: f32,
    pub updated_ago_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionStatus {
    pub symbol: String,
    pub qty: f64,
    pub avg_price: f64,
    pub mark_price: f64,
    pub unrealized_pnl: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntentStatus {
    pub symbol: String,
    pub intent: String, // "enter/exit/hold"
    pub reason: String,

    // intent snapshot
    pub pattern_name: Option<String>,
    pub pattern_timeframe: Option<Timeframe>,
    pub pattern_bias: Option<Bias>,
    pub pattern_confidence: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionStatus {
    pub symbol: String,
    pub action: String, // "place/cancel/replace/none"
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Trace,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn label(self) -> &'static str {
        match self {
            LogLevel::Trace => "TRACE",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            LogLevel::Trace => 0,
            LogLevel::Info => 1,
            LogLevel::Warn => 2,
            LogLevel::Error => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub epoch_secs: u64,
    pub level: LogLevel,
    pub symbol: Option<String>,
    pub message: String,
}

impl LogEntry {
    pub fn rank(&self) -> u8 {
        self.level.rank()
    }
}

// ---------------------------
// Orders + fills (SIM MVP)
// ---------------------------

pub type OrderId = u64;
pub type FillId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderSide {
    Buy,
    Sell,
}

impl OrderSide {
    pub fn label(self) -> &'static str {
        match self {
            OrderSide::Buy => "BUY",
            OrderSide::Sell => "SELL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderType {
    Market,
    Limit,
}

impl OrderType {
    pub fn label(self) -> &'static str {
        match self {
            OrderType::Market => "MKT",
            OrderType::Limit => "LMT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderStatus {
    New,
    Open,
    Filled,
    Canceled,
    Rejected,
}

impl OrderStatus {
    pub fn label(self) -> &'static str {
        match self {
            OrderStatus::New => "NEW",
            OrderStatus::Open => "OPEN",
            OrderStatus::Filled => "FILLED",
            OrderStatus::Canceled => "CANCELED",
            OrderStatus::Rejected => "REJECTED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderView {
    pub id: OrderId,
    pub symbol: String,
    pub side: OrderSide,
    pub order_type: OrderType,
    pub qty: f64,
    pub price: Option<f64>,
    pub status: OrderStatus,
    pub created_epoch_secs: u64,
    pub updated_epoch_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FillView {
    pub id: FillId,
    pub order_id: OrderId,
    pub symbol: String,
    pub side: OrderSide,
    pub qty: f64,
    pub price: f64,
    pub epoch_secs: u64,
}