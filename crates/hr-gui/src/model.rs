use hr_bus::{EngineEvent, ExecPlanView};
use hr_core::*;
use hr_store::schema::JournalRecord;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use tokio::sync::broadcast;

const CHART_WINDOW_DEFAULT: usize = 240;
const CHART_WINDOW_MIN: usize = 30;
const CHART_WINDOW_MAX: usize = 1500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChartViewState {
    window: usize,
    end_offset: usize,
}

impl Default for ChartViewState {
    fn default() -> Self {
        Self {
            window: CHART_WINDOW_DEFAULT,
            end_offset: 0,
        }
    }
}

fn normalize_chart_view_state(mut state: ChartViewState, total: usize) -> ChartViewState {
    let min_window = if total == 0 {
        1
    } else {
        CHART_WINDOW_MIN.min(total).max(1)
    };

    let max_window = if total == 0 {
        CHART_WINDOW_MAX.max(min_window)
    } else {
        CHART_WINDOW_MAX.min(total).max(min_window)
    };

    state.window = state.window.clamp(min_window, max_window);

    let max_end_offset = total.saturating_sub(state.window.min(total));
    state.end_offset = state.end_offset.min(max_end_offset);

    state
}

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

    // durable per-order plan event keyed by symbol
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
    /// If true, chart defaults to the pattern timeframe when a pattern detail is present.
    pub chart_use_pattern_timeframe: bool,

    // -------------------------
    // Chart data (journal-driven)
    // -------------------------
    replay_path: Option<PathBuf>,
    replay_candles_loaded: bool,
    replay_base_candles: BTreeMap<String, Vec<Candle>>, // base candles from journal (usually 15s)

    // -------------------------
    // Replay UX helpers
    // -------------------------
    replay_auto_selected_best_symbol: bool,

    // -------------------------
    // Per-symbol replay/UI caches
    // -------------------------
    position_by_symbol: BTreeMap<String, PositionStatus>,
    intent_by_symbol: BTreeMap<String, IntentStatus>,
    action_by_symbol: BTreeMap<String, ActionStatus>,
    orders_by_symbol: BTreeMap<String, Vec<OrderView>>,
    fills_by_symbol: BTreeMap<String, VecDeque<FillView>>,

    // -------------------------
    // Per-symbol/per-timeframe chart view state
    // -------------------------
    chart_view_by_symbol_tf: BTreeMap<(String, u64), ChartViewState>,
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
            chart_use_pattern_timeframe: true,

            replay_path,
            replay_candles_loaded: false,
            replay_base_candles: BTreeMap::new(),
            replay_auto_selected_best_symbol: false,

            position_by_symbol: BTreeMap::new(),
            intent_by_symbol: BTreeMap::new(),
            action_by_symbol: BTreeMap::new(),
            orders_by_symbol: BTreeMap::new(),
            fills_by_symbol: BTreeMap::new(),

            chart_view_by_symbol_tf: BTreeMap::new(),
        }
    }

    pub fn is_replay_mode(&self) -> bool {
        self.replay_path.is_some()
    }

    pub fn replay_symbol_count(&self) -> usize {
        self.replay_base_candles.len()
    }

    pub fn has_replay_candles_for(&self, sym: &str) -> bool {
        self.replay_base_candles.contains_key(sym)
    }

    pub fn replay_base_candle_count_for(&self, sym: &str) -> usize {
        self.replay_base_candles
            .get(sym)
            .map(|v| v.len())
            .unwrap_or(0)
    }

    pub fn selected_symbol_has_replay_candles(&self) -> bool {
        self.has_replay_candles_for(&self.selected_symbol)
    }

    pub fn selected_symbol_has_status(&self) -> bool {
        self.selected_symbol_status().is_some()
    }

    pub fn selected_symbol_has_detail(&self) -> bool {
        self.selected_pattern_detail().is_some()
    }

    pub fn selected_symbol_has_position_snapshot(&self) -> bool {
        self.position.is_some() || self.position_by_symbol.contains_key(&self.selected_symbol)
    }

    pub fn selected_symbol_has_intent_snapshot(&self) -> bool {
        self.intent.is_some() || self.intent_by_symbol.contains_key(&self.selected_symbol)
    }

    pub fn selected_symbol_has_action_snapshot(&self) -> bool {
        self.action.is_some() || self.action_by_symbol.contains_key(&self.selected_symbol)
    }

    pub fn selected_symbol_has_exec_plan_snapshot(&self) -> bool {
        self.exec_plan.is_some() || self.exec_plan_by_symbol.contains_key(&self.selected_symbol)
    }

    pub fn selected_symbol_has_orders_snapshot(&self) -> bool {
        !self.orders.is_empty() || self.orders_by_symbol.contains_key(&self.selected_symbol)
    }

    pub fn selected_symbol_has_fills_snapshot(&self) -> bool {
        !self.fills.is_empty() || self.fills_by_symbol.contains_key(&self.selected_symbol)
    }

    pub fn selected_symbol_has_any_replay_context(&self) -> bool {
        self.selected_symbol_has_replay_candles()
            || self.selected_symbol_has_status()
            || self.selected_symbol_has_detail()
            || self.selected_symbol_has_position_snapshot()
            || self.selected_symbol_has_intent_snapshot()
            || self.selected_symbol_has_action_snapshot()
            || self.selected_symbol_has_exec_plan_snapshot()
            || self.selected_symbol_has_orders_snapshot()
            || self.selected_symbol_has_fills_snapshot()
    }

    pub fn has_position_for(&self, sym: &str) -> bool {
        self.position_by_symbol.contains_key(sym)
    }

    pub fn has_intent_for(&self, sym: &str) -> bool {
        self.intent_by_symbol.contains_key(sym)
    }

    pub fn has_action_for(&self, sym: &str) -> bool {
        self.action_by_symbol.contains_key(sym)
    }

    pub fn has_exec_plan_for(&self, sym: &str) -> bool {
        self.exec_plan_by_symbol.contains_key(sym)
    }

    pub fn has_fills_for(&self, sym: &str) -> bool {
        self.fills_by_symbol
            .get(sym)
            .map(|v| !v.is_empty())
            .unwrap_or(false)
    }

    pub fn replay_badges_for(&self, sym: &str) -> String {
        let mut badges = String::new();

        if self.has_intent_for(sym) {
            badges.push('I');
        }
        if self.has_action_for(sym) {
            badges.push('A');
        }
        if self.has_exec_plan_for(sym) {
            badges.push('P');
        }
        if self.has_fills_for(sym) {
            badges.push('F');
        }

        badges
    }

    pub fn selected_symbol_status(&self) -> Option<&SymbolStatus> {
        self.symbol_status.get(&self.selected_symbol)
    }

    pub fn selected_pattern_detail(&self) -> Option<&PatternTop> {
        self.pattern_detail
            .as_ref()
            .or_else(|| self.pattern_detail_by_symbol.get(&self.selected_symbol))
    }

    pub fn reset_decision_cfg_draft(&mut self) {
        self.decision_cfg_draft = self.decision_cfg.clone();
        self.decision_cfg_dirty = false;
    }

    pub fn mark_decision_cfg_dirty(&mut self) {
        self.decision_cfg_dirty = self.decision_cfg_draft != self.decision_cfg;
    }

    pub fn set_selected_symbol(&mut self, sym: String) {
        self.ensure_symbol_present(sym.clone());

        if self.selected_symbol == sym {
            self.refresh_selected_symbol_views();
            return;
        }

        self.selected_symbol = sym;
        self.refresh_selected_symbol_views();
    }

    pub fn set_selected_timeframe(&mut self, tf: Timeframe) {
        self.selected_timeframe = tf;
    }

    pub fn pump(&mut self) {
        if self.is_replay_mode() {
            self.seed_symbols_from_replay_candles();
        }

        loop {
            match self.rx.try_recv() {
                Ok(ev) => self.apply_event(ev),
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(broadcast::error::TryRecvError::Closed) => break,
            }
        }

        if self.is_replay_mode() {
            self.seed_symbols_from_replay_candles();
            self.maybe_auto_select_best_replay_symbol();
            self.refresh_selected_symbol_views();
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

    fn chart_view_key(sym: &str, tf: Timeframe) -> (String, u64) {
        (sym.to_string(), tf.secs())
    }

    fn chart_view_state_for(&mut self, sym: &str, tf: Timeframe, total: usize) -> ChartViewState {
        let key = Self::chart_view_key(sym, tf);
        let current = self
            .chart_view_by_symbol_tf
            .get(&key)
            .copied()
            .unwrap_or_default();

        let normalized = normalize_chart_view_state(current, total);

        if self.chart_view_by_symbol_tf.get(&key).copied() != Some(normalized) {
            self.chart_view_by_symbol_tf.insert(key, normalized);
        }

        normalized
    }

    fn set_chart_view_state(
        &mut self,
        sym: &str,
        tf: Timeframe,
        state: ChartViewState,
        total: usize,
    ) {
        let key = Self::chart_view_key(sym, tf);
        let normalized = normalize_chart_view_state(state, total);
        self.chart_view_by_symbol_tf.insert(key, normalized);
    }

    fn chart_all_candles(&mut self, sym: &str, tf: Timeframe) -> Vec<Candle> {
        self.ensure_replay_candles_loaded();

        let Some(base) = self.replay_base_candles.get(sym) else {
            return vec![];
        };

        if base.is_empty() {
            vec![]
        } else if tf == base[0].timeframe {
            base.clone()
        } else {
            resample(base, tf)
        }
    }

    pub fn chart_total_candles(&mut self, sym: &str, tf: Timeframe) -> usize {
        self.chart_all_candles(sym, tf).len()
    }

    pub fn chart_window_for(&mut self, sym: &str, tf: Timeframe) -> usize {
        let total = self.chart_total_candles(sym, tf);
        self.chart_view_state_for(sym, tf, total).window
    }

    pub fn chart_end_offset_for(&mut self, sym: &str, tf: Timeframe) -> usize {
        let total = self.chart_total_candles(sym, tf);
        self.chart_view_state_for(sym, tf, total).end_offset
    }

    pub fn chart_set_window(&mut self, sym: &str, tf: Timeframe, window: usize) {
        let total = self.chart_total_candles(sym, tf);
        let mut state = self.chart_view_state_for(sym, tf, total);
        state.window = window;
        self.set_chart_view_state(sym, tf, state, total);
    }

    pub fn chart_zoom_steps(&mut self, sym: &str, tf: Timeframe, steps: i32) {
        if steps == 0 {
            return;
        }

        let total = self.chart_total_candles(sym, tf);
        let mut state = self.chart_view_state_for(sym, tf, total);

        let step_size = (state.window / 5).max(10);

        if steps > 0 {
            for _ in 0..steps {
                state.window = state.window.saturating_sub(step_size);
            }
        } else {
            for _ in 0..(-steps) {
                state.window = state.window.saturating_add(step_size);
            }
        }

        self.set_chart_view_state(sym, tf, state, total);
    }

    pub fn chart_pan_bars(&mut self, sym: &str, tf: Timeframe, delta_bars: i32) {
        if delta_bars == 0 {
            return;
        }

        let total = self.chart_total_candles(sym, tf);
        let mut state = self.chart_view_state_for(sym, tf, total);

        if delta_bars > 0 {
            state.end_offset = state.end_offset.saturating_add(delta_bars as usize);
        } else {
            state.end_offset = state.end_offset.saturating_sub((-delta_bars) as usize);
        }

        self.set_chart_view_state(sym, tf, state, total);
    }

    pub fn chart_move_to_latest(&mut self, sym: &str, tf: Timeframe) {
        let total = self.chart_total_candles(sym, tf);
        let mut state = self.chart_view_state_for(sym, tf, total);
        state.end_offset = 0;
        self.set_chart_view_state(sym, tf, state, total);
    }

    pub fn chart_candles_for_view(&mut self, sym: &str, tf: Timeframe) -> Vec<Candle> {
        let all = self.chart_all_candles(sym, tf);
        if all.is_empty() {
            return vec![];
        }

        let total = all.len();
        let state = self.chart_view_state_for(sym, tf, total);
        let end = total.saturating_sub(state.end_offset);
        let start = end.saturating_sub(state.window.min(end));

        all[start..end].to_vec()
    }

    fn ensure_symbol_present(&mut self, sym: String) {
        if !self.symbols.contains(&sym) {
            self.symbols.push(sym);
            self.symbols.sort();
        }
        self.maybe_autoselect_symbol();
    }

    fn maybe_autoselect_symbol(&mut self) {
        if self.symbols.is_empty() {
            return;
        }

        if !self.symbols.iter().any(|s| s == &self.selected_symbol) {
            if let Some(sym) = self.symbols.first().cloned() {
                self.selected_symbol = sym;
            }
        }
    }

    fn seed_symbols_from_replay_candles(&mut self) {
        self.ensure_replay_candles_loaded();

        let keys: Vec<String> = self.replay_base_candles.keys().cloned().collect();
        for sym in keys {
            self.ensure_symbol_present(sym);
        }

        self.refresh_selected_symbol_views();
    }

    fn replay_activity_score_for(&self, sym: &str) -> u64 {
        let fills = self
            .fills_by_symbol
            .get(sym)
            .map(|v| v.len() as u64)
            .unwrap_or(0);

        let orders = self
            .orders_by_symbol
            .get(sym)
            .map(|v| v.len() as u64)
            .unwrap_or(0);

        let mut score = 0u64;

        if self.has_replay_candles_for(sym) {
            score += 1;
        }
        if self.symbol_status.contains_key(sym) {
            score += 5;
        }
        if self.pattern_detail_by_symbol.contains_key(sym) {
            score += 10;
        }
        if self.has_position_for(sym) {
            score += 50;
        }
        if self.has_intent_for(sym) {
            score += 150;
        }
        if self.has_action_for(sym) {
            score += 250;
        }
        if self.has_exec_plan_for(sym) {
            score += 500;
        }

        score += orders * 25;
        score += fills * 1000;

        score
    }

    fn maybe_auto_select_best_replay_symbol(&mut self) {
        if !self.is_replay_mode() || self.replay_auto_selected_best_symbol || self.symbols.is_empty()
        {
            return;
        }

        let best = self
            .symbols
            .iter()
            .cloned()
            .map(|sym| {
                let score = self.replay_activity_score_for(&sym);
                let fill_count = self
                    .fills_by_symbol
                    .get(&sym)
                    .map(|v| v.len() as u64)
                    .unwrap_or(0);
                (score, fill_count, sym)
            })
            .max_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

        if let Some((best_score, _fill_count, best_sym)) = best {
            let current_score = self.replay_activity_score_for(&self.selected_symbol);
            if best_score > current_score || !self.symbols.iter().any(|s| s == &self.selected_symbol)
            {
                self.selected_symbol = best_sym;
            }
        }

        self.replay_auto_selected_best_symbol = true;
    }

    fn refresh_selected_symbol_views(&mut self) {
        let sym = self.selected_symbol.clone();

        self.pattern_detail = self.pattern_detail_by_symbol.get(&sym).cloned();
        self.exec_plan = self.exec_plan_by_symbol.get(&sym).cloned();
        self.position = self.position_by_symbol.get(&sym).cloned();
        self.intent = self.intent_by_symbol.get(&sym).cloned();
        self.action = self.action_by_symbol.get(&sym).cloned();
        self.orders = self.orders_by_symbol.get(&sym).cloned().unwrap_or_default();
        self.fills = self
            .fills_by_symbol
            .get(&sym)
            .cloned()
            .unwrap_or_default();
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
                let sym = s.symbol.clone();
                self.ensure_symbol_present(sym.clone());
                self.symbol_status.insert(sym.clone(), s);
                if sym == self.selected_symbol {
                    self.refresh_selected_symbol_views();
                }
            }

            EngineEvent::PatternDetail { symbol, detail } => {
                let sym = symbol.clone();
                self.ensure_symbol_present(sym.clone());
                self.pattern_detail_by_symbol.insert(sym.clone(), detail);

                if sym == self.selected_symbol {
                    self.refresh_selected_symbol_views();
                }
            }

            EngineEvent::Position(p) => {
                let sym = p.symbol.clone();
                self.ensure_symbol_present(sym.clone());
                self.position_by_symbol.insert(sym.clone(), p);

                if sym == self.selected_symbol {
                    self.refresh_selected_symbol_views();
                }
            }

            EngineEvent::Intent(i) => {
                let sym = i.symbol.clone();
                self.ensure_symbol_present(sym.clone());
                self.intent_by_symbol.insert(sym.clone(), i);

                if sym == self.selected_symbol {
                    self.refresh_selected_symbol_views();
                }
            }

            EngineEvent::Action(a) => {
                let sym = a.symbol.clone();
                self.ensure_symbol_present(sym.clone());
                self.action_by_symbol.insert(sym.clone(), a);

                if sym == self.selected_symbol {
                    self.refresh_selected_symbol_views();
                }
            }

            EngineEvent::ExecPlanned { symbol, plan } => {
                let sym = symbol.clone();
                self.ensure_symbol_present(sym.clone());
                self.exec_plan_by_symbol.insert(sym.clone(), plan);

                if sym == self.selected_symbol {
                    self.refresh_selected_symbol_views();
                }
            }

            EngineEvent::OrdersSnapshot { symbol, orders } => {
                let sym = symbol.clone();
                self.ensure_symbol_present(sym.clone());
                self.orders_by_symbol.insert(sym.clone(), orders);

                if sym == self.selected_symbol {
                    self.refresh_selected_symbol_views();
                }
            }

            EngineEvent::FillsSnapshot { symbol, fills } => {
                let sym = symbol.clone();
                self.ensure_symbol_present(sym.clone());

                let mut deq = VecDeque::from(fills);
                while deq.len() > 30 {
                    deq.pop_back();
                }

                self.fills_by_symbol.insert(sym.clone(), deq);

                if sym == self.selected_symbol {
                    self.refresh_selected_symbol_views();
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