// crates/hr-gui/src/tabs/chart.rs

use crate::model::UiModel;
use crate::widgets::{candle_plot, overlays, pattern_annot};
use eframe::egui;
use hr_core::{FillView, OrderSide};
use std::collections::BTreeSet;

pub fn patterns_panel(ui: &mut egui::Ui, m: &mut UiModel) {
    ui.heading("Chart");
    ui.add_space(8.0);

    // Copy fields we need so we don't borrow m immutably while calling &mut methods.
    let selected_symbol = m.selected_symbol.clone();
    let selected_tf = m.selected_timeframe;

    // Snapshot pattern detail so we can use it inside plot closure without borrow fights.
    let pat = m.pattern_detail.clone();
    let chart_tf = pat.as_ref().map(|p| p.timeframe).unwrap_or(selected_tf);

    ui.horizontal(|ui| {
        ui.label("Selected:");
        ui.strong(&selected_symbol);
        ui.separator();

        ui.label("TF:");
        ui.strong(selected_tf.label());

        if chart_tf != selected_tf {
            ui.separator();
            ui.label("Chart uses:");
            ui.strong(chart_tf.label());
        }

        ui.separator();

        let replay = std::env::var("HOODRUNNER_REPLAY")
            .ok()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

        ui.label("Source:");
        ui.strong(if replay { "REPLAY journal" } else { "live events" });
    });

    ui.add_space(6.0);

    // -----------------------
    // Pattern Audit Mode toggles (chart overlay filters)
    // -----------------------
    ui.group(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Overlays:");

            ui.checkbox(&mut m.chart_show_level, "Level");
            ui.checkbox(&mut m.chart_show_guide, "Guide");
            ui.checkbox(&mut m.chart_show_target, "Target");
            ui.checkbox(&mut m.chart_show_invalidation, "Invalidation");

            ui.separator();
            ui.checkbox(&mut m.chart_show_fallback, "Fallback (parse hints/why)");

            ui.separator();

            if ui.button("All").clicked() {
                m.chart_show_level = true;
                m.chart_show_guide = true;
                m.chart_show_target = true;
                m.chart_show_invalidation = true;
                m.chart_show_fallback = true;
            }
            if ui.button("None").clicked() {
                m.chart_show_level = false;
                m.chart_show_guide = false;
                m.chart_show_target = false;
                m.chart_show_invalidation = false;
                // keep fallback as-is; it only matters when overlays are absent
            }
            if ui.button("Only structured").clicked() {
                m.chart_show_level = true;
                m.chart_show_guide = true;
                m.chart_show_target = true;
                m.chart_show_invalidation = true;
                m.chart_show_fallback = false;
            }
        });
    });

    ui.add_space(8.0);

    // Candles from replay journal (best-effort)
    let candles = m.chart_candles(&selected_symbol, chart_tf, 240);

    if candles.is_empty() {
        ui.group(|ui| {
            ui.label("No candle data available for chart.");
            ui.add_space(6.0);
            ui.monospace("Tip: run in Flight Recorder mode:");
            ui.monospace("  HOODRUNNER_REPLAY=./data/paper_from_replay.jsonl cargo run -p hr-gui");
        });

        ui.add_space(10.0);
        explainability_box(ui, m, &selected_symbol);
        return;
    }

    // Overlays (v0.1: EMA20)
    let ema20 = overlays::ema_line(&candles, 20);

    // Fills shown in the right panel are selected-symbol scoped in UiModel.
    // But snapshots can repeat fills, so we dedupe by (id, epoch_secs).
    let fills = dedup_fills(m.fills.iter().cloned().collect());

    // Reconstruct flat->flat trades using the SAME logic shape as hr-cli report.rs
    let trades = reconstruct_trades_from_fills(&fills);

    let pat_for_plot = pat.clone();

    // Snapshot filter so we don't borrow m inside the plot closure.
    let ov_filter = pattern_annot::OverlayFilter {
        show_level: m.chart_show_level,
        show_guide: m.chart_show_guide,
        show_target: m.chart_show_target,
        show_invalidation: m.chart_show_invalidation,
        show_fallback: m.chart_show_fallback,
    };

    ui.group(|ui| {
        candle_plot::plot(ui, &candles, candle_plot::PlotOpts::default(), |p| {
            // Standard overlay
            p.line("EMA20", &ema20);

            // Pattern overlays (prefer structured overlays; optional fallback parsing)
            if let Some(pd) = pat_for_plot.as_ref() {
                pattern_annot::add(p, &candles, pd, ov_filter);
            }

            // Mark fills
            for f in fills.iter() {
                match f.side {
                    OrderSide::Buy => p.marker_buy(f.epoch_secs, f.price),
                    OrderSide::Sell => p.marker_sell(f.epoch_secs, f.price),
                }
            }

            // Draw trade segments (entry_vwap -> exit_vwap)
            for tr in trades.iter() {
                p.segment_trade(tr.entry_epoch, tr.entry_vwap, tr.exit_epoch, tr.exit_vwap);
            }
        });
    });

    // Tiny trade summary so `Trade.pnl` is used (and it’s useful to the operator).
    ui.add_space(8.0);
    ui.group(|ui| {
        ui.label("Trades (reconstructed from fills):");

        if trades.is_empty() {
            ui.label("  (none)");
            return;
        }

        let total_pnl: f64 = trades.iter().map(|t| t.pnl).sum();
        ui.horizontal(|ui| {
            ui.label(format!("count={}", trades.len()));
            ui.separator();
            ui.label(format!("realized_pnl_est={:.4}", total_pnl));
        });

        ui.add_space(6.0);

        // Show last 5 trades (most recent at bottom)
        let start = trades.len().saturating_sub(5);
        egui::Grid::new("recent_trades_grid")
            .striped(true)
            .min_col_width(60.0)
            .show(ui, |ui| {
                ui.strong("entry_ts");
                ui.strong("exit_ts");
                ui.strong("hold_s");
                ui.strong("pnl");
                ui.end_row();

                for t in trades.iter().skip(start) {
                    let hold_s = t.exit_epoch.saturating_sub(t.entry_epoch);
                    ui.monospace(t.entry_epoch.to_string());
                    ui.monospace(t.exit_epoch.to_string());
                    ui.monospace(hold_s.to_string());
                    ui.monospace(format!("{:.4}", t.pnl));
                    ui.end_row();
                }
            });
    });

    ui.add_space(10.0);
    explainability_box(ui, m, &selected_symbol);

    ui.add_space(10.0);
    ui.label("Note: chart candles come from the journal and are resampled deterministically.");
}

// -----------------------
// Trade reconstruction
// -----------------------

fn dedup_fills(mut fills: Vec<FillView>) -> Vec<FillView> {
    // sort deterministically first
    fills.sort_by(|a, b| {
        a.epoch_secs
            .cmp(&b.epoch_secs)
            .then(a.id.cmp(&b.id))
            .then(a.order_id.cmp(&b.order_id))
    });

    let mut seen: BTreeSet<(u64, u64)> = BTreeSet::new(); // (fill_id, epoch)
    let mut out: Vec<FillView> = Vec::new();

    for f in fills {
        let k = (f.id, f.epoch_secs);
        if seen.insert(k) {
            out.push(f);
        }
    }
    out
}

#[derive(Debug, Default, Clone)]
struct Pos {
    qty: f64,
    avg: f64,
    in_trade: bool,
    entry_epoch: u64,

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
            self.buy_qty = 0.0;
            self.buy_notional = 0.0;
            self.sell_qty = 0.0;
            self.sell_notional = 0.0;
            self.trade_realized_pnl = 0.0;
        }
    }

    fn on_buy(&mut self, epoch: u64, qty: f64, price: f64) {
        if qty <= 1e-12 {
            return;
        }
        self.start_trade_if_needed(epoch);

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

    fn on_sell(&mut self, epoch: u64, qty: f64, price: f64) -> f64 {
        if qty <= 1e-12 {
            return 0.0;
        }
        self.start_trade_if_needed(epoch);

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
    entry_epoch: u64,
    exit_epoch: u64,
    entry_vwap: f64,
    exit_vwap: f64,
    pnl: f64,
}

fn reconstruct_trades_from_fills(fills: &[FillView]) -> Vec<Trade> {
    let mut p = Pos::default();
    let mut out: Vec<Trade> = Vec::new();

    for f in fills.iter() {
        match f.side {
            OrderSide::Buy => {
                p.on_buy(f.epoch_secs, f.qty, f.price);
            }
            OrderSide::Sell => {
                let entry_epoch = p.entry_epoch;
                let _realized_slice = p.on_sell(f.epoch_secs, f.qty, f.price);

                // closed trade: long -> flat
                if p.is_flat() && p.in_trade {
                    out.push(Trade {
                        entry_epoch,
                        exit_epoch: f.epoch_secs,
                        entry_vwap: p.entry_vwap(),
                        exit_vwap: p.exit_vwap(),
                        pnl: p.trade_realized_pnl,
                    });
                    p.reset_trade();
                }
            }
        }
    }

    out
}

// -----------------------
// Explainability
// -----------------------

fn explainability_box(ui: &mut egui::Ui, m: &UiModel, selected_symbol: &str) {
    ui.group(|ui| {
        ui.label("Pattern / regime truth (from engine events):");
        ui.add_space(6.0);

        if let Some(s) = m.symbol_status.get(selected_symbol) {
            ui.label(format!("Regime: {}", s.regime.label()));
            ui.label(format!(
                "Top Pattern: {} ({}), conf {:.2}, tf={}",
                s.top_pattern,
                s.bias.label(),
                s.confidence,
                s.timeframe.label()
            ));
        } else {
            ui.label("No SymbolStatus yet.");
        }

        ui.add_space(8.0);
        if let Some(p) = &m.pattern_detail {
            ui.separator();
            ui.add_space(6.0);
            ui.label("Why trace (top):");
            ui.monospace(format!(
                "{} | tf={} | bias={} | conf={:.2}",
                p.name,
                p.timeframe.label(),
                p.bias.label(),
                p.confidence
            ));
            for wp in p.why.iter().take(10) {
                ui.monospace(format!("{:+.2} {}", wp.weight, wp.short));
                if !wp.detail.is_empty() {
                    ui.label(&wp.detail);
                }
            }

            // Show the hints we’re also using for overlays
            if let Some(inv) = &p.invalidation_hint {
                ui.add_space(6.0);
                ui.label(format!("Invalidation: {inv}"));
            }
            if let Some(tgt) = &p.target_hint {
                ui.label(format!("Target: {tgt}"));
            }
        }
    });
}