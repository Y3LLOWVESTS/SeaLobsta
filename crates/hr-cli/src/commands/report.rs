// crates/hr-cli/src/commands/report.rs

use hr_bus::EngineEvent;
use hr_store::schema::JournalRecord;
use std::collections::{BTreeMap, BTreeSet};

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
    qty: f64,                    // planned qty (from ExecPlanned)
    qty_src: Option<String>,     // override / legacy / none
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
        if qty <= 1e-12 {
            return;
        }
        self.start_trade_if_needed(epoch);

        if self.entry_order_id.is_none() {
            self.entry_order_id = Some(order_id);
            self.entry_qty_src = qty_src.map(|s| s.to_string());
            self.entry_plan_qty = plan_qty;
        }

        // Update average cost
        if self.qty.abs() < 1e-12 {
            self.qty = qty;
            self.avg = price;
        } else {
            let new_qty = self.qty + qty;
            let new_avg = ((self.qty * self.avg) + (qty * price)) / new_qty.max(1e-12);
            self.qty = new_qty;
            self.avg = new_avg;
        }

        self.buy_qty += qty;
        self.buy_notional += qty * price;
    }

    /// Returns realized pnl for this sell slice.
    fn on_sell(&mut self, epoch: u64, order_id: u64, qty: f64, price: f64, plan_qty: Option<f64>) -> f64 {
        if qty <= 1e-12 {
            return 0.0;
        }
        self.start_trade_if_needed(epoch);

        self.exit_order_id = Some(order_id);
        self.exit_plan_qty = plan_qty;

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

        self.sell_qty += sell_qty;
        self.sell_notional += sell_qty * price;

        self.trade_realized_pnl += realized;
        realized
    }

    fn is_flat(&self) -> bool {
        self.qty.abs() < 1e-12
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
        if self.buy_qty > 1e-12 {
            self.buy_notional / self.buy_qty
        } else {
            0.0
        }
    }

    fn exit_vwap(&self) -> f64 {
        if self.sell_qty > 1e-12 {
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

#[derive(Debug, Default, Clone)]
struct SymStats {
    trades: u64,
    wins: u64,
    losses: u64,
    realized: f64,
}

pub fn report(input: String, blotter: bool) -> anyhow::Result<()> {
    let it = hr_store::read_jsonl(&input)?;

    // last close per symbol for unrealized
    let mut last_close: BTreeMap<String, f64> = BTreeMap::new();
    let mut last_candle_ts: BTreeMap<String, u64> = BTreeMap::new();

    // de-duped fills
    let mut seen_fills: BTreeSet<(String, u64, u64)> = BTreeSet::new();
    let mut fills: Vec<FillLite> = Vec::new();

    // durable per-order plan map (keyed by (symbol, order_id))
    let mut plans: BTreeMap<(String, u64), PlanLite> = BTreeMap::new();

    // Stream read
    for r in it {
        match r {
            JournalRecord::Candle(c) => {
                last_close.insert(c.symbol.clone(), c.close);
                last_candle_ts.insert(c.symbol.clone(), c.ts_epoch_secs);
            }
            JournalRecord::Event(ev) => match ev {
                EngineEvent::ExecPlanned { symbol, plan } => {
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

    // equity curve based only on realized pnl events (step curve)
    let mut equity: f64 = 0.0;
    let mut peak: f64 = 0.0;
    let mut max_drawdown: f64 = 0.0;

    // per-symbol stats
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

            // Closed trade: long -> flat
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

                // per-symbol aggregates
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

    // metrics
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
        if n > 0 { s / (n as f64) } else { 0.0 }
    };

    let avg_loss = {
        let mut s = 0.0;
        let mut n = 0u64;
        for t in trades.iter().filter(|t| t.pnl < 0.0) {
            s += t.pnl;
            n += 1;
        }
        if n > 0 { s / (n as f64) } else { 0.0 }
    };

    let profit_factor = if gross_loss > 1e-12 {
        gross_profit / gross_loss
    } else if gross_profit > 0.0 {
        f64::INFINITY
    } else {
        0.0
    };

    // Unrealized: mark open positions to last close
    let mut unrealized_total: f64 = 0.0;
    let mut open_lines: Vec<String> = Vec::new();
    for (sym, p) in pos.iter() {
        if p.qty.abs() > 1e-12 {
            if let Some(px) = last_close.get(sym) {
                let u = (px - p.avg) * p.qty;
                unrealized_total += u;
                let ts = last_candle_ts.get(sym).copied().unwrap_or(0);
                open_lines.push(format!(
                    "  {} qty={:.6} avg={:.4} last_close={:.4} uPnL={:.4} last_candle_ts={}",
                    sym, p.qty, p.avg, px, u, ts
                ));
            } else {
                open_lines.push(format!(
                    "  {} qty={:.6} avg={:.4} last_close=(none)",
                    sym, p.qty, p.avg
                ));
            }
        }
    }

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