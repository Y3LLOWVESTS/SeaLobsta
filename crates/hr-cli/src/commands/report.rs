use hr_bus::EngineEvent;
use hr_store::schema::JournalRecord;
use std::collections::{BTreeMap, BTreeSet};

const QTY_EPS: f64 = 1e-9;
const DUST_MIN_NOTIONAL: f64 = 1.0;

#[derive(Debug, Clone)]
struct FillLite {
    symbol: String,
    id: u64,
    order_id: u64,
    epoch_secs: u64,
    side_label: String, // "BUY" / "SELL"
    qty: f64,
    price: f64,
}

#[derive(Debug, Clone)]
struct PlanLite {
    qty: f64,                // planned qty (from ExecPlanned)
    qty_src: Option<String>, // override / legacy / none
}

#[derive(Debug, Default, Clone)]
struct Pos {
    qty: f64,
    avg: f64,

    // Trade lifecycle
    in_trade: bool,
    entry_epoch: u64,

    // Track first entry and last exit order ids (for forensic join)
    entry_order_id: Option<u64>,
    exit_order_id: Option<u64>,
    entry_qty_src: Option<String>,
    entry_plan_qty: Option<f64>,
    exit_plan_qty: Option<f64>,

    // Accumulate trade stats
    buy_qty: f64,
    buy_notional: f64,
    sell_qty: f64,
    sell_notional: f64,

    // Accumulate realized pnl while this trade is open
    trade_realized_pnl: f64,
}

impl Pos {
    fn start_trade_if_needed(&mut self, epoch: u64) {
        if !self.in_trade {
            self.in_trade = true;
            self.entry_epoch = epoch;

            self.entry_order_id = None;
            self.exit_order_id = None;
            self.entry_qty_src = None;
            self.entry_plan_qty = None;
            self.exit_plan_qty = None;

            self.buy_qty = 0.0;
            self.buy_notional = 0.0;
            self.sell_qty = 0.0;
            self.sell_notional = 0.0;
            self.trade_realized_pnl = 0.0;
        }
    }

    fn on_buy(
        &mut self,
        epoch: u64,
        order_id: u64,
        qty: f64,
        price: f64,
        qty_src: Option<&str>,
        plan_qty: Option<f64>,
    ) {
        if qty <= QTY_EPS {
            return;
        }
        self.start_trade_if_needed(epoch);

        if self.entry_order_id.is_none() {
            self.entry_order_id = Some(order_id);
            self.entry_qty_src = qty_src.map(|s| s.to_string());
            self.entry_plan_qty = plan_qty;
        }

        // Update average cost
        if self.qty.abs() < QTY_EPS {
            self.qty = qty;
            self.avg = price;
        } else {
            let new_qty = self.qty + qty;
            let new_avg = ((self.qty * self.avg) + (qty * price)) / new_qty.max(QTY_EPS);
            self.qty = new_qty;
            self.avg = new_avg;
        }

        self.buy_qty += qty;
        self.buy_notional += qty * price;
    }

    /// Returns realized pnl for this sell slice.
    fn on_sell(
        &mut self,
        epoch: u64,
        order_id: u64,
        qty: f64,
        price: f64,
        plan_qty: Option<f64>,
    ) -> f64 {
        if qty <= QTY_EPS {
            return 0.0;
        }
        self.start_trade_if_needed(epoch);

        self.exit_order_id = Some(order_id);
        self.exit_plan_qty = plan_qty;

        let sell_qty = qty.min(self.qty.max(0.0));
        if sell_qty <= QTY_EPS {
            return 0.0;
        }

        let realized = (price - self.avg) * sell_qty;
        self.qty -= sell_qty;

        // Mirror paper-broker dust behavior during forensic reconstruction:
        // if a sell leaves only sub-$1 residue, treat it as flat so report/guardrails
        // agree with the broker's own end-state cleanup semantics.
        if self.qty.abs() < QTY_EPS || is_dust_notional(self.qty.max(0.0), price) {
            self.qty = 0.0;
            self.avg = 0.0;
        }

        self.sell_qty += sell_qty;
        self.sell_notional += sell_qty * price;

        self.trade_realized_pnl += realized;
        realized
    }

    fn is_flat(&self) -> bool {
        self.qty.abs() < QTY_EPS
    }

    fn reset_trade(&mut self) {
        self.in_trade = false;
        self.entry_epoch = 0;

        self.entry_order_id = None;
        self.exit_order_id = None;
        self.entry_qty_src = None;
        self.entry_plan_qty = None;
        self.exit_plan_qty = None;

        self.buy_qty = 0.0;
        self.buy_notional = 0.0;
        self.sell_qty = 0.0;
        self.sell_notional = 0.0;
        self.trade_realized_pnl = 0.0;
    }

    fn entry_vwap(&self) -> f64 {
        if self.buy_qty > QTY_EPS {
            self.buy_notional / self.buy_qty
        } else {
            0.0
        }
    }

    fn exit_vwap(&self) -> f64 {
        if self.sell_qty > QTY_EPS {
            self.sell_notional / self.sell_qty
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone)]
struct Trade {
    symbol: String,
    entry_epoch: u64,
    exit_epoch: u64,
    buy_qty: f64,
    sell_qty: f64,
    entry_vwap: f64,
    exit_vwap: f64,
    pnl: f64,

    entry_order_id: Option<u64>,
    exit_order_id: Option<u64>,
    entry_qty_src: Option<String>,
    entry_plan_qty: Option<f64>,
    exit_plan_qty: Option<f64>,
}

fn fill_key(symbol: &str, id: u64, epoch_secs: u64) -> (String, u64, u64) {
    (symbol.to_string(), id, epoch_secs)
}

fn is_dust_notional(qty: f64, price: f64) -> bool {
    qty.is_finite() && qty > QTY_EPS && price.is_finite() && price > 0.0 && (qty * price) < DUST_MIN_NOTIONAL
}

#[derive(Debug, Default, Clone)]
struct SymStats {
    trades: u64,
    wins: u64,
    losses: u64,
    realized: f64,
}

#[derive(Debug, Default, Clone)]
struct RejectDiag {
    total_actions: u64,
    total_risk_logs: u64,
    total_exec_logs: u64,

    open_order_exists: u64,
    no_stacking: u64,

    by_symbol: BTreeMap<String, u64>,
    by_symbol_open_order_exists: BTreeMap<String, u64>,
    by_symbol_risk: BTreeMap<String, u64>,
    by_symbol_exec: BTreeMap<String, u64>,

    // "why" histogram (from Action.detail, stripped)
    reasons: BTreeMap<String, u64>,
}

#[derive(Debug, Default, Clone)]
struct CooldownDiag {
    set_events: u64,
    scheduled_secs_total: u64,

    // key = "post-exit" | "risk reject" | "exec reject" | "other"
    scheduled_by_kind_secs: BTreeMap<String, u64>,
    set_by_symbol: BTreeMap<String, u64>,

    // intervals per symbol: (start,end)
    intervals: BTreeMap<String, Vec<(u64, u64)>>,

    // computed later
    merged_symbol_secs_total: u64,
    merged_by_symbol_secs: BTreeMap<String, u64>,
}

#[derive(Debug, Default, Clone)]
struct CloseExceptionDiag {
    total: u64,
    below_min_qty: u64,
    below_min_notional: u64,
    below_min_qty_notional: u64,
    by_symbol: BTreeMap<String, u64>,
}

fn note_span(lo: &mut Option<u64>, hi: &mut Option<u64>, t: u64) {
    *lo = Some(match lo {
        Some(x) => (*x).min(t),
        None => t,
    });
    *hi = Some(match hi {
        Some(x) => (*x).max(t),
        None => t,
    });
}

fn strip_reject_prefix(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix("reject:").unwrap_or(t).trim();
    t.to_string()
}

fn parse_cooldown_set(msg: &str) -> Option<(u64, String)> {
    if !msg.starts_with("Cooldown set:") {
        return None;
    }

    let kind = if msg.contains("(post-exit)") {
        "post-exit"
    } else if msg.contains("(risk reject)") {
        "risk reject"
    } else if msg.contains("(exec reject)") {
        "exec reject"
    } else {
        "other"
    }
    .to_string();

    for tok in msg.split_whitespace() {
        if let Some(n) = tok.strip_suffix('s') {
            if let Ok(v) = n.parse::<u64>() {
                return Some((v, kind));
            }
        }
    }
    None
}

fn parse_close_exception(exec_reason: &str) -> Option<&'static str> {
    if exec_reason.contains("qty_adj=close_below_min_qty_notional") {
        Some("close_below_min_qty_notional")
    } else if exec_reason.contains("qty_adj=close_below_min_notional") {
        Some("close_below_min_notional")
    } else if exec_reason.contains("qty_adj=close_below_min_qty") {
        Some("close_below_min_qty")
    } else {
        None
    }
}

fn is_close_like_plan_kind(kind: &str) -> bool {
    kind == "exit" || kind == "flatten"
}

fn total_reject_signals(rej: &RejectDiag) -> u64 {
    rej.total_actions
        .saturating_add(rej.total_risk_logs)
        .saturating_add(rej.total_exec_logs)
}

fn classify_structural_status(reject_free: bool, end_state_flat: bool) -> &'static str {
    if reject_free && end_state_flat {
        "clean"
    } else if reject_free {
        "open_end"
    } else {
        "reject_noise"
    }
}

fn is_rank_eligible(structural_status: &str) -> bool {
    structural_status == "clean"
}

fn ranking_note(structural_status: &str) -> &'static str {
    match structural_status {
        "clean" => "qualified",
        "open_end" => "disqualified_open_end",
        "reject_noise" => "disqualified_reject_noise",
        _ => "unknown",
    }
}

fn merge_intervals(mut v: Vec<(u64, u64)>) -> (u64, Vec<(u64, u64)>) {
    if v.is_empty() {
        return (0, Vec::new());
    }
    v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));

    let mut merged: Vec<(u64, u64)> = Vec::new();
    let mut cur = v[0];

    for (s, e) in v.into_iter().skip(1) {
        if s <= cur.1 {
            cur.1 = cur.1.max(e);
        } else {
            merged.push(cur);
            cur = (s, e);
        }
    }
    merged.push(cur);

    let mut total = 0u64;
    for (s, e) in merged.iter() {
        total = total.saturating_add(e.saturating_sub(*s));
    }
    (total, merged)
}

fn fmt_metric(v: f64, decimals: usize) -> String {
    if v.is_nan() {
        "nan".to_string()
    } else if v.is_infinite() {
        if v.is_sign_positive() {
            "inf".to_string()
        } else {
            "-inf".to_string()
        }
    } else {
        format!("{:.*}", decimals, v)
    }
}

fn activity_band(n_trades: u64) -> &'static str {
    match n_trades {
        0 => "none",
        1..=2 => "sparse",
        3..=6 => "moderate",
        _ => "active",
    }
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}

pub fn report(input: String, blotter: bool) -> anyhow::Result<()> {
    let it = hr_store::read_jsonl(&input)?;

    let mut span_lo: Option<u64> = None;
    let mut span_hi: Option<u64> = None;

    let mut last_close: BTreeMap<String, f64> = BTreeMap::new();
    let mut last_candle_ts: BTreeMap<String, u64> = BTreeMap::new();

    let mut seen_fills: BTreeSet<(String, u64, u64)> = BTreeSet::new();
    let mut fills: Vec<FillLite> = Vec::new();

    let mut plans: BTreeMap<(String, u64), PlanLite> = BTreeMap::new();

    let mut rej = RejectDiag::default();
    let mut cd = CooldownDiag::default();
    let mut close_diag = CloseExceptionDiag::default();

    for r in it {
        match r {
            JournalRecord::Candle(c) => {
                last_close.insert(c.symbol.clone(), c.close);
                last_candle_ts.insert(c.symbol.clone(), c.ts_epoch_secs);
                note_span(&mut span_lo, &mut span_hi, c.ts_epoch_secs);
            }
            JournalRecord::Event(ev) => match ev {
                EngineEvent::ExecPlanned { symbol, plan } => {
                    note_span(&mut span_lo, &mut span_hi, plan.epoch_secs);

                    let close_exception = if is_close_like_plan_kind(&plan.kind) {
                        parse_close_exception(&plan.exec_reason)
                    } else {
                        None
                    };

                    if let Some(which) = close_exception {
                        close_diag.total += 1;
                        *close_diag.by_symbol.entry(symbol.clone()).or_insert(0) += 1;

                        match which {
                            "close_below_min_qty" => close_diag.below_min_qty += 1,
                            "close_below_min_notional" => close_diag.below_min_notional += 1,
                            "close_below_min_qty_notional" => {
                                close_diag.below_min_qty_notional += 1
                            }
                            _ => {}
                        }
                    }

                    plans.insert(
                        (symbol, plan.order_id),
                        PlanLite {
                            qty: plan.qty,
                            qty_src: plan.qty_src,
                        },
                    );
                }
                EngineEvent::FillsSnapshot { symbol, fills: snap } => {
                    for f in snap {
                        note_span(&mut span_lo, &mut span_hi, f.epoch_secs);
                        let key = fill_key(&symbol, f.id, f.epoch_secs);
                        if seen_fills.insert(key) {
                            fills.push(FillLite {
                                symbol: symbol.clone(),
                                id: f.id,
                                order_id: f.order_id,
                                epoch_secs: f.epoch_secs,
                                side_label: f.side.label().to_string(),
                                qty: f.qty,
                                price: f.price,
                            });
                        }
                    }
                }
                EngineEvent::Action(a) => {
                    if a.action == "reject" {
                        rej.total_actions += 1;
                        *rej.by_symbol.entry(a.symbol.clone()).or_insert(0) += 1;

                        if a.detail.contains("open order exists") {
                            rej.open_order_exists += 1;
                            *rej.by_symbol_open_order_exists
                                .entry(a.symbol.clone())
                                .or_insert(0) += 1;
                        }
                        if a.detail.contains("no stacking") {
                            rej.no_stacking += 1;
                        }

                        let why = strip_reject_prefix(&a.detail);
                        *rej.reasons.entry(why).or_insert(0) += 1;
                    }
                }
                EngineEvent::Log(le) => {
                    note_span(&mut span_lo, &mut span_hi, le.epoch_secs);

                    if le.message.starts_with("Risk rejected:") {
                        rej.total_risk_logs += 1;
                        if let Some(sym) = le.symbol.as_ref() {
                            *rej.by_symbol_risk.entry(sym.clone()).or_insert(0) += 1;
                        }
                    }
                    if le.message.starts_with("Exec rejected:") {
                        rej.total_exec_logs += 1;
                        if let Some(sym) = le.symbol.as_ref() {
                            *rej.by_symbol_exec.entry(sym.clone()).or_insert(0) += 1;
                        }
                    }

                    if let Some(sym) = le.symbol.as_ref() {
                        if let Some((secs, kind)) = parse_cooldown_set(&le.message) {
                            cd.set_events += 1;
                            cd.scheduled_secs_total = cd.scheduled_secs_total.saturating_add(secs);
                            *cd.scheduled_by_kind_secs.entry(kind).or_insert(0) += secs;
                            *cd.set_by_symbol.entry(sym.clone()).or_insert(0) += 1;

                            let end = le.epoch_secs.saturating_add(secs);
                            cd.intervals
                                .entry(sym.clone())
                                .or_default()
                                .push((le.epoch_secs, end));
                        }
                    }
                }
                _ => {}
            },
        }
    }

    fills.sort_by(|a, b| {
        a.epoch_secs
            .cmp(&b.epoch_secs)
            .then(a.symbol.cmp(&b.symbol))
            .then(a.id.cmp(&b.id))
    });

    let mut pos: BTreeMap<String, Pos> = BTreeMap::new();
    let mut trades: Vec<Trade> = Vec::new();

    let mut realized_total: f64 = 0.0;
    let mut gross_profit: f64 = 0.0;
    let mut gross_loss: f64 = 0.0;

    let mut equity: f64 = 0.0;
    let mut peak: f64 = 0.0;
    let mut max_drawdown: f64 = 0.0;

    let mut sym_stats: BTreeMap<String, SymStats> = BTreeMap::new();

    for f in fills.iter() {
        let p = pos.entry(f.symbol.clone()).or_default();
        let key = (f.symbol.clone(), f.order_id);
        let plan = plans.get(&key);

        if f.side_label == "BUY" {
            let qty_src = plan.and_then(|pl| pl.qty_src.as_deref());
            let plan_qty = plan.map(|pl| pl.qty);
            p.on_buy(f.epoch_secs, f.order_id, f.qty, f.price, qty_src, plan_qty);
            continue;
        }

        if f.side_label == "SELL" {
            let entry_epoch = p.entry_epoch;
            let plan_qty = plan.map(|pl| pl.qty);

            let realized = p.on_sell(f.epoch_secs, f.order_id, f.qty, f.price, plan_qty);

            if realized.abs() > 1e-12 {
                realized_total += realized;
                if realized >= 0.0 {
                    gross_profit += realized;
                } else {
                    gross_loss += -realized;
                }

                equity += realized;
                if equity > peak {
                    peak = equity;
                }
                let dd = peak - equity;
                if dd > max_drawdown {
                    max_drawdown = dd;
                }
            }

            if p.is_flat() && p.in_trade {
                let tr = Trade {
                    symbol: f.symbol.clone(),
                    entry_epoch,
                    exit_epoch: f.epoch_secs,
                    buy_qty: p.buy_qty,
                    sell_qty: p.sell_qty,
                    entry_vwap: p.entry_vwap(),
                    exit_vwap: p.exit_vwap(),
                    pnl: p.trade_realized_pnl,
                    entry_order_id: p.entry_order_id,
                    exit_order_id: p.exit_order_id,
                    entry_qty_src: p.entry_qty_src.clone(),
                    entry_plan_qty: p.entry_plan_qty,
                    exit_plan_qty: p.exit_plan_qty,
                };
                trades.push(tr.clone());

                let st = sym_stats.entry(tr.symbol.clone()).or_default();
                st.trades += 1;
                st.realized += tr.pnl;
                if tr.pnl > 0.0 {
                    st.wins += 1;
                } else if tr.pnl < 0.0 {
                    st.losses += 1;
                }

                p.reset_trade();
            }

            continue;
        }
    }

    {
        let mut total_merged = 0u64;
        let mut by_sym: BTreeMap<String, u64> = BTreeMap::new();
        for (sym, ivs) in cd.intervals.clone().into_iter() {
            let (secs, _merged) = merge_intervals(ivs);
            total_merged = total_merged.saturating_add(secs);
            if secs > 0 {
                by_sym.insert(sym, secs);
            }
        }
        cd.merged_symbol_secs_total = total_merged;
        cd.merged_by_symbol_secs = by_sym;
    }

    let n_trades = trades.len() as u64;
    let wins = trades.iter().filter(|t| t.pnl > 0.0).count() as u64;
    let losses = trades.iter().filter(|t| t.pnl < 0.0).count() as u64;
    let win_rate = if n_trades > 0 {
        (wins as f64) / (n_trades as f64)
    } else {
        0.0
    };

    let avg_win = {
        let mut s = 0.0;
        let mut n = 0u64;
        for t in trades.iter().filter(|t| t.pnl > 0.0) {
            s += t.pnl;
            n += 1;
        }
        if n > 0 {
            s / (n as f64)
        } else {
            0.0
        }
    };

    let avg_loss = {
        let mut s = 0.0;
        let mut n = 0u64;
        for t in trades.iter().filter(|t| t.pnl < 0.0) {
            s += t.pnl;
            n += 1;
        }
        if n > 0 {
            s / (n as f64)
        } else {
            0.0
        }
    };

    let profit_factor = if gross_loss > 1e-12 {
        gross_profit / gross_loss
    } else if gross_profit > 0.0 {
        f64::INFINITY
    } else {
        0.0
    };

    let mut unrealized_total: f64 = 0.0;
    let mut open_lines: Vec<String> = Vec::new();
    let mut dust_open_positions_ignored: u64 = 0;

    for (sym, p) in pos.iter() {
        if p.qty.abs() <= QTY_EPS {
            continue;
        }

        let ref_px = last_close.get(sym).copied().unwrap_or(p.avg.max(0.0));
        if is_dust_notional(p.qty.max(0.0), ref_px) {
            dust_open_positions_ignored += 1;
            continue;
        }

        if let Some(px) = last_close.get(sym) {
            let u = (px - p.avg) * p.qty;
            unrealized_total += u;
            let ts = last_candle_ts.get(sym).copied().unwrap_or(0);
            open_lines.push(format!(
                "  {} qty={:.6} avg={:.4} last_close={:.4} notional={:.4} uPnL={:.4} last_candle_ts={}",
                sym,
                p.qty,
                p.avg,
                px,
                p.qty * px,
                u,
                ts
            ));
        } else {
            open_lines.push(format!(
                "  {} qty={:.6} avg={:.4} last_close=(none)",
                sym, p.qty, p.avg
            ));
        }
    }

    let open_positions_count = open_lines.len() as u64;
    let reject_signals_total = total_reject_signals(&rej);
    let reject_free = reject_signals_total == 0;
    let end_state_flat = open_positions_count == 0;
    let activity = activity_band(n_trades);
    let structural_status = classify_structural_status(reject_free, end_state_flat);
    let rank_eligible = is_rank_eligible(structural_status);
    let rank_note = ranking_note(structural_status);

    let run_span_secs = match (span_lo, span_hi) {
        (Some(a), Some(b)) if b >= a => b - a,
        _ => 0,
    };

    println!("{}", input);
    println!("unique_fills={}", fills.len());
    println!("trades_closed={}", n_trades);
    println!(
        "realized_pnl={:.4} unrealized_pnl={:.4} total_pnl_est={:.4}",
        realized_total,
        unrealized_total,
        realized_total + unrealized_total
    );
    println!(
        "win_rate={:.1}% wins={} losses={} avg_win={:.4} avg_loss={:.4} profit_factor={:.3} max_drawdown={:.4}",
        win_rate * 100.0,
        wins,
        losses,
        avg_win,
        avg_loss,
        profit_factor,
        max_drawdown
    );

    println!("compare_trades_closed={}", n_trades);
    println!("compare_realized_pnl={}", fmt_metric(realized_total, 4));
    println!("compare_unrealized_pnl={}", fmt_metric(unrealized_total, 4));
    println!(
        "compare_total_pnl_est={}",
        fmt_metric(realized_total + unrealized_total, 4)
    );
    println!("compare_profit_factor={}", fmt_metric(profit_factor, 3));
    println!("compare_max_drawdown={}", fmt_metric(max_drawdown, 4));

    println!(
        "rejects_total={} risk_rejects={} exec_rejects={} reject_signals_total={} open_order_exists={} no_stacking={}",
        rej.total_actions,
        rej.total_risk_logs,
        rej.total_exec_logs,
        reject_signals_total,
        rej.open_order_exists,
        rej.no_stacking
    );
    println!(
        "cooldown_set_events={} cooldown_scheduled_secs={} cooldown_merged_symbol_secs={} run_span_secs={}",
        cd.set_events, cd.scheduled_secs_total, cd.merged_symbol_secs_total, run_span_secs
    );
    println!(
        "close_exceptions_total={} close_exceptions_below_min_qty={} close_exceptions_below_min_notional={} close_exceptions_below_min_qty_notional={}",
        close_diag.total,
        close_diag.below_min_qty,
        close_diag.below_min_notional,
        close_diag.below_min_qty_notional
    );

    println!("compare_rejects_total={}", reject_signals_total);
    println!(
        "compare_cooldown_merged_symbol_secs={}",
        cd.merged_symbol_secs_total
    );
    println!("compare_activity_band={}", activity);
    println!("compare_open_positions_count={}", open_positions_count);
    println!(
        "compare_dust_open_positions_ignored={}",
        dust_open_positions_ignored
    );
    println!("compare_close_exceptions_total={}", close_diag.total);
    println!(
        "compare_close_exceptions_below_min_notional={}",
        close_diag.below_min_notional + close_diag.below_min_qty_notional
    );
    println!(
        "compare_end_state_flat={}",
        if end_state_flat { 1 } else { 0 }
    );
    println!("compare_reject_free={}", if reject_free { 1 } else { 0 });
    println!("compare_structural_status={}", structural_status);
    println!(
        "compare_rank_eligible={}",
        if rank_eligible { 1 } else { 0 }
    );
    println!("compare_rank_note={}", rank_note);

    println!(
        "assessment activity_band={} reject_free={} end_state_flat={} reject_signals_total={} open_positions_count={} dust_open_positions_ignored={} close_exceptions_total={} structural_status={} rank_eligible={}",
        activity,
        yes_no(reject_free),
        yes_no(end_state_flat),
        reject_signals_total,
        open_positions_count,
        dust_open_positions_ignored,
        close_diag.total,
        structural_status,
        yes_no(rank_eligible)
    );

    if !sym_stats.is_empty() {
        println!();
        println!("PER-SYMBOL");
        println!("  symbol trades win_rate realized");
        for (sym, st) in sym_stats.iter() {
            let wr = if st.trades > 0 {
                (st.wins as f64) / (st.trades as f64) * 100.0
            } else {
                0.0
            };
            println!("  {} {} {:.1}% {:.4}", sym, st.trades, wr, st.realized);
        }
    }

    if !close_diag.by_symbol.is_empty() {
        println!();
        println!("CLOSE-ONLY MIN-EXCEPTIONS");
        println!("  symbol close_exceptions");
        for (sym, n) in close_diag.by_symbol.iter() {
            println!("  {} {}", sym, n);
        }
    }

    if !rej.by_symbol.is_empty() || !cd.merged_by_symbol_secs.is_empty() {
        println!();
        println!("REJECTS+COOLDOWNS (per symbol)");
        println!("  symbol rejects open_order_exists risk_rejects exec_rejects cooldown_secs");
        let mut syms: BTreeSet<String> = BTreeSet::new();
        for k in rej.by_symbol.keys() {
            syms.insert(k.clone());
        }
        for k in cd.merged_by_symbol_secs.keys() {
            syms.insert(k.clone());
        }

        for sym in syms {
            let r = rej.by_symbol.get(&sym).copied().unwrap_or(0);
            let roe = rej
                .by_symbol_open_order_exists
                .get(&sym)
                .copied()
                .unwrap_or(0);
            let rr = rej.by_symbol_risk.get(&sym).copied().unwrap_or(0);
            let er = rej.by_symbol_exec.get(&sym).copied().unwrap_or(0);
            let cs = cd.merged_by_symbol_secs.get(&sym).copied().unwrap_or(0);
            println!("  {} {} {} {} {} {}", sym, r, roe, rr, er, cs);
        }
    }

    if !cd.scheduled_by_kind_secs.is_empty() {
        println!();
        println!("COOLDOWN BREAKDOWN (scheduled secs by kind)");
        let mut keys: Vec<_> = cd.scheduled_by_kind_secs.keys().cloned().collect();
        keys.sort();
        for k in keys {
            let v = cd.scheduled_by_kind_secs.get(&k).copied().unwrap_or(0);
            println!("  {}={}", k, v);
        }
    }

    if !rej.reasons.is_empty() {
        println!();
        println!("TOP REJECT REASONS");
        let mut v: Vec<(String, u64)> =
            rej.reasons.iter().map(|(k, v)| (k.clone(), *v)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (i, (why, n)) in v.into_iter().take(12).enumerate() {
            println!("  {:>2}. {} (n={})", i + 1, why, n);
        }
    }

    if !open_lines.is_empty() {
        println!();
        println!("OPEN POSITIONS");
        for l in open_lines {
            println!("{}", l);
        }
    }

    if blotter {
        println!();
        println!("BLOTTER (flat->flat, accurate pnl)");
        if trades.is_empty() {
            println!("  (none)");
        } else {
            println!("  symbol entry_ts exit_ts hold_s buy_qty sell_qty entry_vwap exit_vwap pnl entry_ord exit_ord entry_qty_src entry_plan_qty exit_plan_qty");
            for t in &trades {
                let hold_s = t.exit_epoch.saturating_sub(t.entry_epoch);
                let src = t.entry_qty_src.clone().unwrap_or_else(|| "-".to_string());
                let epq = t
                    .entry_plan_qty
                    .map(|v| format!("{:.6}", v))
                    .unwrap_or_else(|| "-".to_string());
                let xpq = t
                    .exit_plan_qty
                    .map(|v| format!("{:.6}", v))
                    .unwrap_or_else(|| "-".to_string());

                println!(
                    "  {} {} {} {} {:.6} {:.6} {:.4} {:.4} {:.4} {:?} {:?} {} {} {}",
                    t.symbol,
                    t.entry_epoch,
                    t.exit_epoch,
                    hold_s,
                    t.buy_qty,
                    t.sell_qty,
                    t.entry_vwap,
                    t.exit_vwap,
                    t.pnl,
                    t.entry_order_id,
                    t.exit_order_id,
                    src,
                    epq,
                    xpq
                );
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_close_exception_prefers_most_specific_variant() {
        let msg =
            "ok: exit_long; qty_adj=close_below_min_qty_notional; spread: 0.0 bps; slippage: 0.0";
        assert_eq!(
            parse_close_exception(msg),
            Some("close_below_min_qty_notional")
        );
    }

    #[test]
    fn total_reject_signals_sums_all_categories() {
        let mut rej = RejectDiag::default();
        rej.total_actions = 2;
        rej.total_risk_logs = 3;
        rej.total_exec_logs = 4;
        assert_eq!(total_reject_signals(&rej), 9);
    }

    #[test]
    fn merge_intervals_merges_overlaps_and_touches() {
        let (secs, merged) = merge_intervals(vec![(10, 20), (15, 25), (25, 30), (40, 50)]);
        assert_eq!(secs, 30);
        assert_eq!(merged, vec![(10, 30), (40, 50)]);
    }

    #[test]
    fn classify_structural_status_matches_guardrails() {
        assert_eq!(classify_structural_status(true, true), "clean");
        assert_eq!(classify_structural_status(true, false), "open_end");
        assert_eq!(classify_structural_status(false, true), "reject_noise");
        assert_eq!(classify_structural_status(false, false), "reject_noise");
    }

    #[test]
    fn rank_eligibility_is_clean_only() {
        assert!(is_rank_eligible("clean"));
        assert!(!is_rank_eligible("open_end"));
        assert!(!is_rank_eligible("reject_noise"));
    }

    #[test]
    fn ranking_note_matches_status() {
        assert_eq!(ranking_note("clean"), "qualified");
        assert_eq!(ranking_note("open_end"), "disqualified_open_end");
        assert_eq!(ranking_note("reject_noise"), "disqualified_reject_noise");
    }
}