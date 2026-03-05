// crates/hr-gui/src/model.rs

use hr_bus::{EngineEvent, ExecPlanView};
use hr_core::*;
use hr_store::schema::JournalRecord;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use tokio::sync::broadcast;

pub struct UiFilters {
    pub level_min: LogLevel,
    pub symbol: Option<String>,
}

impl UiFilters {
    pub fn new() -> Self {
        Self {
            level_min: LogLevel::Trace,
            symbol: None,
        }
    }
}

pub struct UiModel {
    rx: broadcast::Receiver<EngineEvent>,

    pub bot: BotStatus,

    // operator config (truth + draft)
    pub decision_cfg: DecisionConfig,
    pub decision_cfg_draft: DecisionConfig,
    pub decision_cfg_dirty: bool,

    pub symbols: Vec<String>,
    pub selected_symbol: String,
    pub selected_timeframe: Timeframe,
    pub symbol_status: BTreeMap<String, SymbolStatus>,

    pub pattern_detail: Option<PatternTop>,
    /// Latest PatternTop per symbol (used for watchlist indicators + instant UI on selection)
    pub pattern_detail_by_symbol: BTreeMap<String, PatternTop>,

    pub position: Option<PositionStatus>,
    pub intent: Option<IntentStatus>,
    pub action: Option<ActionStatus>,

    // NEW: exec plan cache (durable per-order plan event keyed by order_id)
    pub exec_plan_by_symbol: BTreeMap<String, ExecPlanView>,
    pub exec_plan: Option<ExecPlanView>,

    pub orders: Vec<OrderView>,
    pub fills: VecDeque<FillView>,

    pub filters: UiFilters,
    pub logs: VecDeque<LogEntry>,
    pub logs_cap: usize,

    // -------------------------
    // Chart overlay filters (Pattern Audit Mode)
    // -------------------------
    pub chart_show_level: bool,
    pub chart_show_guide: bool,
    pub chart_show_target: bool,
    pub chart_show_invalidation: bool,
    /// If false, we do NOT parse numeric hints/why-trace for overlays when structured overlays are absent.
    pub chart_show_fallback: bool,

    // -------------------------
    // Chart data (journal-driven)
    // -------------------------
    replay_path: Option<PathBuf>,
    replay_candles_loaded: bool,
    replay_base_candles: BTreeMap<String, Vec<Candle>>, // base candles from journal (usually 15s)
}

impl UiModel {
    pub fn new(bus: &hr_bus::Bus) -> Self {
        let rx = bus.subscribe_events();
        let cfg = DecisionConfig::default();

        let replay_path = std::env::var("HOODRUNNER_REPLAY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        Self {
            rx,
            bot: BotStatus {
                mode: Mode::Sim,
                state: BotState::Idle,
                health: Health::Ok,
                uptime_secs: 0,
                entries_disabled: false,
                cancel_all_armed: false,
                flatten_armed: false,
                pause_until_epoch_secs: None,
                cooldown_symbol: None,
                cooldown_remaining_secs: None,
                day_pnl_abs: None,
                day_pnl_pct: None,
            },

            decision_cfg: cfg.clone(),
            decision_cfg_draft: cfg,
            decision_cfg_dirty: false,

            symbols: vec![],
            selected_symbol: "BTC-USD".to_string(),
            selected_timeframe: Timeframe::M5,
            symbol_status: BTreeMap::new(),

            pattern_detail: None,
            pattern_detail_by_symbol: BTreeMap::new(),

            position: None,
            intent: None,
            action: None,

            exec_plan_by_symbol: BTreeMap::new(),
            exec_plan: None,

            orders: vec![],
            fills: VecDeque::new(),

            filters: UiFilters::new(),
            logs: VecDeque::new(),
            logs_cap: 500,

            // Pattern Audit Mode defaults: show everything, keep fallback enabled for older journals
            chart_show_level: true,
            chart_show_guide: true,
            chart_show_target: true,
            chart_show_invalidation: true,
            chart_show_fallback: true,

            replay_path,
            replay_candles_loaded: false,
            replay_base_candles: BTreeMap::new(),
        }
    }

    pub fn reset_decision_cfg_draft(&mut self) {
        self.decision_cfg_draft = self.decision_cfg.clone();
        self.decision_cfg_dirty = false;
    }

    pub fn mark_decision_cfg_dirty(&mut self) {
        self.decision_cfg_dirty = self.decision_cfg_draft != self.decision_cfg;
    }

    pub fn set_selected_symbol(&mut self, sym: String) {
        if self.selected_symbol == sym {
            return;
        }

        self.selected_symbol = sym.clone();

        // Instant UI: show cached PatternTop for this symbol (if we have one)
        self.pattern_detail = self.pattern_detail_by_symbol.get(&sym).cloned();

        // show cached exec plan (if any)
        self.exec_plan = self.exec_plan_by_symbol.get(&sym).cloned();

        self.position = None;
        self.intent = None;
        self.action = None;
        self.orders.clear();
        self.fills.clear();
    }

    pub fn set_selected_timeframe(&mut self, tf: Timeframe) {
        self.selected_timeframe = tf;
    }

    pub fn pump(&mut self) {
        loop {
            match self.rx.try_recv() {
                Ok(ev) => self.apply_event(ev),
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(broadcast::error::TryRecvError::Closed) => break,
            }
        }
    }

    /// Lazily load candles from the replay journal (Flight Recorder mode).
    pub fn ensure_replay_candles_loaded(&mut self) {
        if self.replay_candles_loaded {
            return;
        }
        let Some(path) = self.replay_path.clone() else {
            self.replay_candles_loaded = true;
            return;
        };

        let reader = match hr_store::read_jsonl(&path) {
            Ok(r) => r,
            Err(_) => {
                self.replay_candles_loaded = true;
                return;
            }
        };

        let mut by_sym: BTreeMap<String, Vec<Candle>> = BTreeMap::new();
        for rec in reader {
            if let JournalRecord::Candle(c) = rec {
                by_sym.entry(c.symbol.clone()).or_default().push(c);
            }
        }

        // sort ascending
        for (_sym, v) in by_sym.iter_mut() {
            v.sort_by_key(|c| c.ts_epoch_secs);
        }

        self.replay_base_candles = by_sym;
        self.replay_candles_loaded = true;
    }

    /// Chart candles for the selected symbol at the requested timeframe.
    /// Source: replay journal candles (base timeframe) resampled deterministically.
    pub fn chart_candles(&mut self, sym: &str, tf: Timeframe, max: usize) -> Vec<Candle> {
        self.ensure_replay_candles_loaded();

        let Some(base) = self.replay_base_candles.get(sym) else {
            return vec![];
        };

        let mut out = if base.is_empty() {
            vec![]
        } else if tf == base[0].timeframe {
            base.clone()
        } else {
            resample(base, tf)
        };

        if out.len() > max {
            out = out[out.len().saturating_sub(max)..].to_vec();
        }
        out
    }

    fn apply_event(&mut self, ev: EngineEvent) {
        match ev {
            EngineEvent::BotStatus(b) => self.bot = b,

            EngineEvent::DecisionConfig(cfg) => {
                self.decision_cfg = cfg.clone();
                if !self.decision_cfg_dirty {
                    self.decision_cfg_draft = cfg;
                }
            }

            EngineEvent::SymbolStatus(s) => {
                if !self.symbols.contains(&s.symbol) {
                    self.symbols.push(s.symbol.clone());
                    self.symbols.sort();
                }
                self.symbol_status.insert(s.symbol.clone(), s);
            }
            EngineEvent::PatternDetail { symbol, detail } => {
                self.pattern_detail_by_symbol
                    .insert(symbol.clone(), detail.clone());

                if symbol == self.selected_symbol {
                    self.pattern_detail = Some(detail);
                }
            }
            EngineEvent::Position(p) => {
                if p.symbol == self.selected_symbol {
                    self.position = Some(p);
                }
            }
            EngineEvent::Intent(i) => {
                if i.symbol == self.selected_symbol {
                    self.intent = Some(i);
                }
            }
            EngineEvent::Action(a) => {
                if a.symbol == self.selected_symbol {
                    self.action = Some(a);
                }
            }

            EngineEvent::ExecPlanned { symbol, plan } => {
                self.exec_plan_by_symbol.insert(symbol.clone(), plan.clone());
                if symbol == self.selected_symbol {
                    self.exec_plan = Some(plan);
                }
            }

            EngineEvent::OrdersSnapshot { symbol, orders } => {
                if symbol == self.selected_symbol {
                    self.orders = orders;
                }
            }
            EngineEvent::FillsSnapshot { symbol, fills } => {
                if symbol == self.selected_symbol {
                    self.fills = VecDeque::from(fills);
                    while self.fills.len() > 30 {
                        self.fills.pop_back();
                    }
                }
            }
            EngineEvent::Log(e) => {
                if e.rank() < self.filters.level_min.rank() {
                    return;
                }
                if let Some(sym) = &self.filters.symbol {
                    if e.symbol.as_deref() != Some(sym.as_str()) {
                        return;
                    }
                }

                self.logs.push_front(e);
                while self.logs.len() > self.logs_cap {
                    self.logs.pop_back();
                }
            }
        }
    }
}

/// Deterministic resample: base candles -> higher timeframe candles via bucket aggregation.
/// Assumes `base` sorted ascending by ts_epoch_secs.
fn resample(base: &[Candle], target_tf: Timeframe) -> Vec<Candle> {
    if base.is_empty() {
        return vec![];
    }
    let sym = base[0].symbol.clone();

    fn bucket_start(ts: u64, tf: Timeframe) -> u64 {
        let w = tf.secs().max(1);
        (ts / w) * w
    }

    let mut out: Vec<Candle> = Vec::new();

    let mut cur_bucket: Option<u64> = None;
    let mut o = 0.0;
    let mut h = 0.0;
    let mut l = 0.0;
    let mut c = 0.0;
    let mut v = 0.0;

    for b in base.iter() {
        let bs = bucket_start(b.ts_epoch_secs, target_tf);

        match cur_bucket {
            None => {
                cur_bucket = Some(bs);
                o = b.open;
                h = b.high;
                l = b.low;
                c = b.close;
                v = b.volume;
            }
            Some(cb) if cb == bs => {
                h = h.max(b.high);
                l = l.min(b.low);
                c = b.close;
                v += b.volume;
            }
            Some(cb) => {
                out.push(Candle {
                    symbol: sym.clone(),
                    timeframe: target_tf,
                    ts_epoch_secs: cb,
                    open: o,
                    high: h,
                    low: l,
                    close: c,
                    volume: v,
                });

                cur_bucket = Some(bs);
                o = b.open;
                h = b.high;
                l = b.low;
                c = b.close;
                v = b.volume;
            }
        }
    }

    if let Some(cb) = cur_bucket {
        out.push(Candle {
            symbol: sym,
            timeframe: target_tf,
            ts_epoch_secs: cb,
            open: o,
            high: h,
            low: l,
            close: c,
            volume: v,
        });
    }

    out
}