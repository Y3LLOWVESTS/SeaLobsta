// crates/hr-cli/src/commands/summary.rs

use hr_bus::EngineEvent;
use hr_store::schema::JournalRecord;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, Clone)]
struct CandleStats {
    first_ts: u64,
    last_ts: u64,
    n: u64,
}

impl CandleStats {
    fn update_ts(&mut self, ts_epoch_secs: u64) {
        if self.n == 0 {
            self.first_ts = ts_epoch_secs;
            self.last_ts = ts_epoch_secs;
        } else {
            self.first_ts = self.first_ts.min(ts_epoch_secs);
            self.last_ts = self.last_ts.max(ts_epoch_secs);
        }
        self.n += 1;
    }
}

#[derive(Debug, Default, Clone)]
struct Pos {
    qty: f64,
    avg: f64,
}

impl Pos {
    fn on_buy(&mut self, qty: f64, price: f64) {
        if qty <= 1e-12 {
            return;
        }
        if self.qty.abs() < 1e-12 {
            self.qty = qty;
            self.avg = price;
            return;
        }
        let new_qty = self.qty + qty;
        let new_avg = ((self.qty * self.avg) + (qty * price)) / new_qty.max(1e-12);
        self.qty = new_qty;
        self.avg = new_avg;
    }

    fn on_sell(&mut self, qty: f64, price: f64) -> f64 {
        if qty <= 1e-12 {
            return 0.0;
        }
        let sell_qty = qty.min(self.qty.max(0.0));
        if sell_qty <= 1e-12 {
            return 0.0;
        }
        let realized = (price - self.avg) * sell_qty;
        self.qty -= sell_qty;

        if self.qty.abs() < 1e-12 {
            self.qty = 0.0;
            self.avg = 0.0;
        }
        realized
    }
}

#[derive(Debug, Default, Clone)]
struct PatternDiag {
    n: u64,
    bullish: u64,
    bearish: u64,
    neutral: u64,
    max_conf: f32,
    // store a small sample reservoir (cheap) for rough quantiles
    conf_samples: Vec<f32>,
    would_enter: u64, // bullish && conf >= enter_conf_at_time
}

impl PatternDiag {
    fn push(&mut self, bias_label: &str, conf: f32, enter_conf: f32) {
        self.n += 1;

        match bias_label {
            "Bullish" => self.bullish += 1,
            "Bearish" => self.bearish += 1,
            _ => self.neutral += 1,
        }

        if conf > self.max_conf {
            self.max_conf = conf;
        }

        // reservoir-ish: keep at most 4096 samples per symbol
        if self.conf_samples.len() < 4096 {
            self.conf_samples.push(conf);
        } else {
            let idx = (self.n as usize) % self.conf_samples.len();
            self.conf_samples[idx] = conf;
        }

        if bias_label == "Bullish" && conf >= enter_conf {
            self.would_enter += 1;
        }
    }

    fn pct(x: u64, n: u64) -> f64 {
        if n == 0 {
            0.0
        } else {
            (x as f64) * 100.0 / (n as f64)
        }
    }

    fn p95(&self) -> f32 {
        if self.conf_samples.is_empty() {
            return 0.0;
        }
        let mut v = self.conf_samples.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let idx = ((v.len() as f64) * 0.95).floor() as usize;
        v[idx.min(v.len() - 1)]
    }
}

#[derive(Debug, Clone, Default)]
struct DecisionCfgSnap {
    strategy: String,
    enter_conf: f32,
    exit_conf: f32,
    trade_all: bool,
}

fn event_key(ev: &EngineEvent) -> &'static str {
    match ev {
        EngineEvent::BotStatus(_) => "BotStatus",
        EngineEvent::DecisionConfig(_) => "DecisionConfig",
        EngineEvent::SymbolStatus(_) => "SymbolStatus",
        EngineEvent::PatternDetail { .. } => "PatternDetail",
        EngineEvent::Position(_) => "Position",
        EngineEvent::Intent(_) => "Intent",
        EngineEvent::Action(_) => "Action",
        EngineEvent::ExecPlanned { .. } => "ExecPlanned",
        EngineEvent::OrdersSnapshot { .. } => "OrdersSnapshot",
        EngineEvent::FillsSnapshot { .. } => "FillsSnapshot",
        EngineEvent::Log(_) => "Log",
    }
}

fn fill_key(symbol: &str, id: u64, epoch_secs: u64) -> (String, u64, u64) {
    (symbol.to_string(), id, epoch_secs)
}

fn env_f32(k: &str) -> Option<f32> {
    std::env::var(k).ok().and_then(|s| s.trim().parse::<f32>().ok())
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

fn merge_intervals(mut v: Vec<(u64, u64)>) -> u64 {
    if v.is_empty() {
        return 0;
    }
    v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut total = 0u64;

    let mut cur = v[0];
    for (s, e) in v.into_iter().skip(1) {
        if s <= cur.1 {
            cur.1 = cur.1.max(e);
        } else {
            total = total.saturating_add(cur.1.saturating_sub(cur.0));
            cur = (s, e);
        }
    }
    total = total.saturating_add(cur.1.saturating_sub(cur.0));
    total
}

pub fn summary(input: String) -> anyhow::Result<()> {
    let it = hr_store::read_jsonl(&input)?;

    let mut records: u64 = 0;
    let mut candle_records: u64 = 0;
    let mut event_records: u64 = 0;

    let mut candles_by_symbol: BTreeMap<String, CandleStats> = BTreeMap::new();
    let mut events_by_variant: BTreeMap<&'static str, u64> = BTreeMap::new();

    // fills de-dupe
    let mut seen_fills: BTreeSet<(String, u64, u64)> = BTreeSet::new();
    let mut unique_fills_total: u64 = 0;
    let mut unique_fills_by_symbol: BTreeMap<String, u64> = BTreeMap::new();

    let mut buy_notional: f64 = 0.0;
    let mut sell_notional: f64 = 0.0;
    let mut realized_pnl: f64 = 0.0;

    let mut pos: BTreeMap<String, Pos> = BTreeMap::new();

    // Pattern diagnostics
    // Start with env default, but if we see DecisionConfig in the journal, we update live.
    let mut enter_conf_active = env_f32("HOODRUNNER_ENTER_CONF")
        .unwrap_or(0.62)
        .clamp(0.10, 0.98);
    let mut pat: BTreeMap<String, PatternDiag> = BTreeMap::new();

    // capture last seen decision config from journal (so operator tuning shows up in summary)
    let mut last_cfg: Option<DecisionCfgSnap> = None;

    // Exec planned diagnostics (qty_src breakdown)
    let mut exec_plans_total: u64 = 0;
    let mut exec_plans_by_symbol: BTreeMap<String, u64> = BTreeMap::new();
    let mut exec_qty_src_by_symbol: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();

    // NEW: Reject diagnostics (ActionStatus)
    let mut reject_actions_total: u64 = 0;
    let mut reject_actions_open_order_exists: u64 = 0;
    let mut reject_actions_no_stacking: u64 = 0;
    let mut reject_actions_by_symbol: BTreeMap<String, u64> = BTreeMap::new();
    let mut reject_reasons: BTreeMap<String, u64> = BTreeMap::new();

    // NEW: Cooldown diagnostics (LogEntry "Cooldown set: ...")
    let mut cooldown_set_events: u64 = 0;
    let mut cooldown_scheduled_secs: u64 = 0;
    let mut cooldown_scheduled_by_kind_secs: BTreeMap<String, u64> = BTreeMap::new();
    let mut cooldown_intervals_by_symbol: BTreeMap<String, Vec<(u64, u64)>> = BTreeMap::new();

    for r in it {
        records += 1;

        match r {
            JournalRecord::Candle(c) => {
                candle_records += 1;
                candles_by_symbol
                    .entry(c.symbol.clone())
                    .or_default()
                    .update_ts(c.ts_epoch_secs);
            }
            JournalRecord::Event(ev) => {
                event_records += 1;

                let k = event_key(&ev);
                *events_by_variant.entry(k).or_insert(0) += 1;

                match ev {
                    EngineEvent::DecisionConfig(cfg) => {
                        // Keep a local snapshot without needing hr-core as a direct dependency.
                        enter_conf_active = cfg.enter_conf.clamp(0.10, 0.98);
                        last_cfg = Some(DecisionCfgSnap {
                            strategy: cfg.strategy.label().to_string(),
                            enter_conf: cfg.enter_conf,
                            exit_conf: cfg.exit_conf,
                            trade_all: cfg.trade_all,
                        });
                    }

                    EngineEvent::PatternDetail { symbol, detail } => {
                        // Uses current enter_conf_active (which tracks journaled config if present).
                        let bias_label = detail.bias.label();
                        pat.entry(symbol)
                            .or_default()
                            .push(bias_label, detail.confidence, enter_conf_active);
                    }

                    EngineEvent::ExecPlanned { symbol, plan } => {
                        exec_plans_total += 1;
                        *exec_plans_by_symbol.entry(symbol.clone()).or_insert(0) += 1;

                        let src = plan.qty_src.clone().unwrap_or_else(|| "none".to_string());
                        *exec_qty_src_by_symbol
                            .entry(symbol)
                            .or_default()
                            .entry(src)
                            .or_insert(0) += 1;
                    }

                    EngineEvent::Action(a) => {
                        if a.action == "reject" {
                            reject_actions_total += 1;
                            *reject_actions_by_symbol.entry(a.symbol.clone()).or_insert(0) += 1;

                            if a.detail.contains("open order exists") {
                                reject_actions_open_order_exists += 1;
                            }
                            if a.detail.contains("no stacking") {
                                reject_actions_no_stacking += 1;
                            }

                            let why = strip_reject_prefix(&a.detail);
                            *reject_reasons.entry(why).or_insert(0) += 1;
                        }
                    }

                    EngineEvent::Log(le) => {
                        if let (Some(sym), Some((secs, kind))) =
                            (le.symbol.clone(), parse_cooldown_set(&le.message))
                        {
                            cooldown_set_events += 1;
                            cooldown_scheduled_secs = cooldown_scheduled_secs.saturating_add(secs);
                            *cooldown_scheduled_by_kind_secs.entry(kind).or_insert(0) += secs;

                            let end = le.epoch_secs.saturating_add(secs);
                            cooldown_intervals_by_symbol
                                .entry(sym)
                                .or_default()
                                .push((le.epoch_secs, end));
                        }
                    }

                    EngineEvent::FillsSnapshot { symbol, fills } => {
                        for f in fills {
                            let key = fill_key(&symbol, f.id, f.epoch_secs);
                            if seen_fills.insert(key) {
                                unique_fills_total += 1;
                                *unique_fills_by_symbol.entry(symbol.clone()).or_insert(0) += 1;

                                let notional = f.qty * f.price;
                                match f.side.label() {
                                    "BUY" => {
                                        buy_notional += notional;
                                        pos.entry(symbol.clone())
                                            .or_default()
                                            .on_buy(f.qty, f.price);
                                    }
                                    "SELL" => {
                                        sell_notional += notional;
                                        let p = pos.entry(symbol.clone()).or_default();
                                        realized_pnl += p.on_sell(f.qty, f.price);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }

                    _ => {}
                }
            }
        }
    }

    let mut cooldown_merged_symbol_secs_total: u64 = 0;
    for (_sym, ivs) in cooldown_intervals_by_symbol.iter() {
        cooldown_merged_symbol_secs_total =
            cooldown_merged_symbol_secs_total.saturating_add(merge_intervals(ivs.clone()));
    }

    println!("{}", input);
    println!("records={}", records);
    println!("candles={}", candle_records);
    println!("events={}", event_records);
    println!();

    println!("CANDLES (by symbol)");
    if candles_by_symbol.is_empty() {
        println!("  (none)");
    } else {
        for (sym, st) in candles_by_symbol.iter() {
            println!(
                "  {}: n={} first_ts={} last_ts={} span={}s",
                sym,
                st.n,
                st.first_ts,
                st.last_ts,
                st.last_ts.saturating_sub(st.first_ts)
            );
        }
    }
    println!();

    println!("EVENTS (by variant)");
    if events_by_variant.is_empty() {
        println!("  (none)");
    } else {
        for (k, v) in events_by_variant.iter() {
            println!("  {}={}", k, v);
        }
    }
    println!();

    println!("DECISION CONFIG (last seen in journal)");
    match &last_cfg {
        Some(c) => {
            println!(
                "  strategy={} enter_conf={:.2} exit_conf={:.2} trade_all={}",
                c.strategy, c.enter_conf, c.exit_conf, c.trade_all
            );
            println!("  NOTE: pattern diagnostics use enter_conf as it changed over time in the journal.");
        }
        None => {
            println!(
                "  (none in journal) using env/default enter_conf={:.2} for pattern diagnostics",
                enter_conf_active
            );
        }
    }
    println!();

    println!("PATTERN DIAGNOSTICS (from PatternDetail)");
    println!("  symbol n bullish% bearish% neutral% max_conf p95_conf would_enter");
    if pat.is_empty() {
        println!("  (none)");
    } else {
        for (sym, d) in pat.iter() {
            let p95 = d.p95();
            println!(
                "  {} {} {:.1}% {:.1}% {:.1}% {:.2} {:.2} {}",
                sym,
                d.n,
                PatternDiag::pct(d.bullish, d.n),
                PatternDiag::pct(d.bearish, d.n),
                PatternDiag::pct(d.neutral, d.n),
                d.max_conf,
                p95,
                d.would_enter
            );
        }
    }
    println!();

    println!("EXEC PLANS (from ExecPlanned)");
    println!("  exec_plans_total={}", exec_plans_total);
    if exec_plans_by_symbol.is_empty() {
        println!("  exec_plans_by_symbol: (none)");
    } else {
        println!("  exec_plans_by_symbol:");
        for (sym, n) in exec_plans_by_symbol.iter() {
            println!("    {}={}", sym, n);
            if let Some(m) = exec_qty_src_by_symbol.get(sym) {
                let mut keys: Vec<_> = m.keys().cloned().collect();
                keys.sort();
                for k in keys {
                    let v = m.get(&k).copied().unwrap_or(0);
                    println!("      qty_src.{}={}", k, v);
                }
            }
        }
    }
    println!();

    println!("REJECTS+COOLDOWNS (quick)");
    println!(
        "  reject_actions_total={} open_order_exists={} no_stacking={}",
        reject_actions_total, reject_actions_open_order_exists, reject_actions_no_stacking
    );
    if !reject_actions_by_symbol.is_empty() {
        println!("  reject_actions_by_symbol:");
        for (sym, n) in reject_actions_by_symbol.iter() {
            println!("    {}={}", sym, n);
        }
    }
    if !reject_reasons.is_empty() {
        let mut v: Vec<(String, u64)> = reject_reasons.iter().map(|(k, v)| (k.clone(), *v)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        println!("  top_reject_reasons:");
        for (i, (why, n)) in v.into_iter().take(8).enumerate() {
            println!("    {:>2}. {} (n={})", i + 1, why, n);
        }
    }
    println!(
        "  cooldown_set_events={} cooldown_scheduled_secs={} cooldown_merged_symbol_secs={}",
        cooldown_set_events, cooldown_scheduled_secs, cooldown_merged_symbol_secs_total
    );
    if !cooldown_scheduled_by_kind_secs.is_empty() {
        let mut keys: Vec<_> = cooldown_scheduled_by_kind_secs.keys().cloned().collect();
        keys.sort();
        println!("  cooldown_scheduled_by_kind_secs:");
        for k in keys {
            let v = cooldown_scheduled_by_kind_secs.get(&k).copied().unwrap_or(0);
            println!("    {}={}", k, v);
        }
    }
    println!();

    println!("FILLS (unique, de-duped across snapshots)");
    println!("  unique_fills_total={}", unique_fills_total);
    if unique_fills_by_symbol.is_empty() {
        println!("  unique_fills_by_symbol: (none)");
    } else {
        println!("  unique_fills_by_symbol:");
        for (sym, n) in unique_fills_by_symbol.iter() {
            println!("    {}={}", sym, n);
        }
    }
    println!(
        "  notional_buy={:.2} notional_sell={:.2} net_cashflow(SELL-BUY)={:.2}",
        buy_notional,
        sell_notional,
        sell_notional - buy_notional
    );
    println!("  realized_pnl_estimate={:.2}", realized_pnl);
    println!("  NOTE: realized_pnl_estimate is computed from fills; unmatched open position PnL is not included.");

    Ok(())
}