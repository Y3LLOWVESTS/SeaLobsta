// crates/hr-gui/src/tabs/chart.rs

use crate::model::UiModel;
use crate::widgets::{candle_plot, overlays, pattern_annot};
use eframe::egui;
use hr_core::{DecisionConfig, FillView, IntentStatus, OrderSide, PatternTop, Timeframe};
use std::collections::BTreeSet;

pub fn patterns_panel(ui: &mut egui::Ui, m: &mut UiModel) {
    ui.heading("Chart");
    ui.add_space(6.0);

    // Copy fields we need so we don't borrow m immutably while calling &mut methods.
    let selected_symbol = m.selected_symbol.clone();
    let selected_tf = m.selected_timeframe;

    // Snapshot pattern detail so we can use it inside plot closure without borrow fights.
    let pat = m.pattern_detail.clone();
    let use_pattern_tf = m.chart_use_pattern_timeframe;
    let chart_tf = if use_pattern_tf {
        pat.as_ref().map(|p| p.timeframe).unwrap_or(selected_tf)
    } else {
        selected_tf
    };

    let replay = std::env::var("HOODRUNNER_REPLAY")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    ui.horizontal_wrapped(|ui| {
        ui.label("Selected:");
        ui.strong(&selected_symbol);
        ui.separator();

        ui.label("UI TF:");
        ui.strong(selected_tf.label());

        ui.separator();
        ui.label("Chart TF:");
        if chart_tf != selected_tf {
            ui.strong(format!("{} (pattern)", chart_tf.label()));
        } else {
            ui.strong(format!("{} (selected)", chart_tf.label()));
        }

        ui.separator();
        ui.label("Source:");
        ui.strong(if replay { "REPLAY journal" } else { "live events" });
    });

    ui.add_space(4.0);

    // -----------------------
    // Compact overlay controls
    // -----------------------
    ui.horizontal_wrapped(|ui| {
        ui.label("Overlays:");

        ui.checkbox(&mut m.chart_show_level, "Level");
        ui.checkbox(&mut m.chart_show_guide, "Guide");
        ui.checkbox(&mut m.chart_show_target, "Target");
        ui.checkbox(&mut m.chart_show_invalidation, "Invalidation");
        ui.checkbox(&mut m.chart_show_fallback, "Fallback");
        ui.checkbox(&mut m.chart_use_pattern_timeframe, "Use pattern TF");

        ui.separator();

        if ui.small_button("All").clicked() {
            m.chart_show_level = true;
            m.chart_show_guide = true;
            m.chart_show_target = true;
            m.chart_show_invalidation = true;
            m.chart_show_fallback = true;
        }
        if ui.small_button("None").clicked() {
            m.chart_show_level = false;
            m.chart_show_guide = false;
            m.chart_show_target = false;
            m.chart_show_invalidation = false;
            // fallback left as-is on purpose
        }
        if ui.small_button("Only structured").clicked() {
            m.chart_show_level = true;
            m.chart_show_guide = true;
            m.chart_show_target = true;
            m.chart_show_invalidation = true;
            m.chart_show_fallback = false;
        }
    });

    ui.add_space(4.0);

    // -----------------------
    // Chart window controls
    // -----------------------
    let total_candles = m.chart_total_candles(&selected_symbol, chart_tf);
    let view_window = m.chart_window_for(&selected_symbol, chart_tf);
    let end_offset = m.chart_end_offset_for(&selected_symbol, chart_tf);

    let visible_end = total_candles.saturating_sub(end_offset);
    let visible_start = visible_end.saturating_sub(view_window.min(visible_end));

    let can_pan_older = visible_start > 0;
    let can_pan_newer = end_offset > 0;

    ui.horizontal_wrapped(|ui| {
        ui.label("Window:");
        if total_candles == 0 {
            ui.strong("no data");
        } else {
            ui.strong(format!(
                "{}..{} / {} candles",
                visible_start.saturating_add(1),
                visible_end,
                total_candles
            ));
        }

        ui.separator();
        ui.label("Status:");
        if end_offset == 0 {
            ui.strong("latest");
        } else {
            ui.strong(format!("historical (+{} bars)", end_offset));
        }

        ui.separator();

        let older_step = (view_window / 4).max(10) as i32;

        if ui
            .add_enabled(can_pan_older, egui::Button::new("← Older"))
            .clicked()
        {
            m.chart_pan_bars(&selected_symbol, chart_tf, older_step);
        }
        if ui
            .add_enabled(can_pan_newer, egui::Button::new("Newer →"))
            .clicked()
        {
            m.chart_pan_bars(&selected_symbol, chart_tf, -older_step);
        }

        if ui.small_button("− Zoom out").clicked() {
            m.chart_zoom_steps(&selected_symbol, chart_tf, -1);
        }
        if ui.small_button("+ Zoom in").clicked() {
            m.chart_zoom_steps(&selected_symbol, chart_tf, 1);
        }

        if ui
            .add_enabled(end_offset > 0, egui::Button::new("Latest"))
            .clicked()
        {
            m.chart_move_to_latest(&selected_symbol, chart_tf);
        }

        ui.separator();
        ui.label("Quick:");
        for sz in [60usize, 120, 240, 480, 960] {
            let selected = view_window == sz;
            if ui.selectable_label(selected, sz.to_string()).clicked() {
                m.chart_set_window(&selected_symbol, chart_tf, sz);
            }
        }
    });

    egui::CollapsingHeader::new("Audit details / helper text")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(
                    "Wicks are candle high/low shadows. Dense 15s charts can look wick-heavy by design.",
                )
                .small(),
            );

            ui.add_space(6.0);
            cone_audit_banner(ui, pat.as_ref(), m.intent.as_ref(), &m.decision_cfg);

            ui.label(
                egui::RichText::new(
                    "Mouse controls: drag to pan, scroll to zoom, double-click to snap back to latest. Hover fill triangles or trade segments for quick audit detail.",
                )
                .small(),
            );
        });

    ui.add_space(6.0);

    // Candles from replay journal (windowed)
    let candles = m.chart_candles_for_view(&selected_symbol, chart_tf);

    if candles.is_empty() {
        ui.group(|ui| {
            ui.label("No candle data available for chart.");
            ui.add_space(6.0);
            ui.monospace("Tip: run in Flight Recorder mode:");
            ui.monospace("  HOODRUNNER_REPLAY=./data/paper_from_replay.jsonl cargo run -p hr-gui");
        });

        ui.add_space(10.0);
        explainability_box(ui, m, &selected_symbol, selected_tf, chart_tf);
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

    let plot_response = ui
        .group(|ui| {
            candle_plot::plot(
                ui,
                &candles,
                candle_plot::PlotOpts {
                    height: 360.0,
                    clipped_left: visible_start > 0,
                    clipped_right: end_offset > 0,
                    at_latest: end_offset == 0,
                    history_offset_bars: end_offset,
                    ..candle_plot::PlotOpts::default()
                },
                |p| {
                    // Standard overlay
                    p.line("EMA20", &ema20);

                    // Pattern overlays (prefer structured overlays; optional fallback parsing)
                    if let Some(pd) = pat_for_plot.as_ref() {
                        pattern_annot::add(p, &candles, pd, ov_filter);
                    }

                    // Mark fills with hoverable audit detail.
                    for f in fills.iter() {
                        let title = fill_marker_title(f);
                        let detail = fill_marker_detail_lines(f);
                        match f.side {
                            OrderSide::Buy => {
                                p.marker_buy_labeled(f.epoch_secs, f.price, title, detail)
                            }
                            OrderSide::Sell => {
                                p.marker_sell_labeled(f.epoch_secs, f.price, title, detail)
                            }
                        }
                    }

                    // Draw trade segments (entry_vwap -> exit_vwap) with hoverable audit detail.
                    for tr in trades.iter() {
                        p.segment_trade_labeled(
                            tr.entry_epoch,
                            tr.entry_vwap,
                            tr.exit_epoch,
                            tr.exit_vwap,
                            trade_title(tr),
                            trade_detail_lines(tr),
                        );
                    }
                },
            )
        })
        .inner;

    if plot_response.interaction.pan_bars != 0 {
        m.chart_pan_bars(&selected_symbol, chart_tf, plot_response.interaction.pan_bars);
    }
    if plot_response.interaction.zoom_steps != 0 {
        m.chart_zoom_steps(&selected_symbol, chart_tf, plot_response.interaction.zoom_steps);
    }
    if plot_response.interaction.reset_to_latest {
        m.chart_move_to_latest(&selected_symbol, chart_tf);
    }

    ui.add_space(6.0);
    ui.group(|ui| {
        ui.horizontal_wrapped(|ui| {
            if let (Some(first), Some(last)) = (candles.first(), candles.last()) {
                ui.monospace(format!(
                    "range {} → {} | span={} | bars={}",
                    format_epoch_compact(first.ts_epoch_secs),
                    format_epoch_compact(last.ts_epoch_secs),
                    format_span_secs(last.ts_epoch_secs.saturating_sub(first.ts_epoch_secs)),
                    candles.len()
                ));
            }

            ui.separator();
            ui.monospace(format!(
                "Replay hydration: symbols={} | selected={} | base_candles={} | status={} | detail={}",
                m.symbols.len(),
                selected_symbol,
                total_candles,
                if m.symbol_status.contains_key(&selected_symbol) {
                    "yes"
                } else {
                    "no"
                },
                if m.pattern_detail.is_some() { "yes" } else { "no" }
            ));
        });

        if let Some(h) = plot_response.hover {
            ui.add_space(4.0);
            ui.monospace(format!(
                "hover: bar {}/{} | {} | O {} H {} L {} C {} | cursor {}",
                h.candle_index + 1,
                candles.len(),
                format_epoch_compact(h.ts_epoch_secs),
                format_price(h.open),
                format_price(h.high),
                format_price(h.low),
                format_price(h.close),
                format_price(h.pointer_price)
            ));
        } else {
            ui.add_space(4.0);
            ui.monospace("hover: move over the chart to inspect bar time / price / OHLC");
        }

        if let Some(focus) = plot_response.focus.as_ref() {
            ui.add_space(4.0);
            ui.monospace(format!("focus: {}", focus.title));
            for line in focus.lines.iter() {
                ui.monospace(format!("  {line}"));
            }
        } else {
            ui.add_space(4.0);
            ui.monospace("focus: hover a fill triangle or trade segment for quick audit detail");
        }
    });

    ui.add_space(8.0);
    ui.group(|ui| {
        ui.label("Trade audit (reconstructed from fills):");

        if trades.is_empty() {
            ui.label("  (none)");
        } else {
            let total_pnl: f64 = trades.iter().map(|t| t.pnl).sum();
            let avg_pnl = total_pnl / (trades.len() as f64).max(1.0);

            ui.horizontal_wrapped(|ui| {
                ui.label(format!("count={}", trades.len()));
                ui.separator();
                ui.label(format!("realized_pnl_est={:.4}", total_pnl));
                ui.separator();
                ui.label(format!("avg_pnl={:.4}", avg_pnl));
            });

            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .max_height(170.0)
                .show(ui, |ui| {
                    egui::Grid::new("trade_audit_grid")
                        .striped(true)
                        .min_col_width(56.0)
                        .show(ui, |ui| {
                            ui.strong("trade");
                            ui.strong("entry");
                            ui.strong("exit");
                            ui.strong("hold");
                            ui.strong("entry_px");
                            ui.strong("exit_px");
                            ui.strong("move_bps");
                            ui.strong("pnl");
                            ui.strong("fills");
                            ui.end_row();

                            for t in trades.iter().rev().take(8) {
                                let hold_s = t.exit_epoch.saturating_sub(t.entry_epoch);
                                ui.monospace(format!("T{}", t.id));
                                ui.monospace(format_epoch_compact(t.entry_epoch));
                                ui.monospace(format_epoch_compact(t.exit_epoch));
                                ui.monospace(format_span_secs(hold_s));
                                ui.monospace(format_price(t.entry_vwap));
                                ui.monospace(format_price(t.exit_vwap));
                                ui.monospace(format!(
                                    "{:+.1}",
                                    vwap_move_bps(t.entry_vwap, t.exit_vwap)
                                ));
                                ui.colored_label(trade_pnl_color(t.pnl), format!("{:+.4}", t.pnl));
                                ui.monospace(format!("{}/{}", t.buy_fill_count, t.sell_fill_count));
                                ui.end_row();
                            }
                        });
                });

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Hover fill triangles or trade segments on the chart for quick audit detail. For the full joined intent/action/pattern reasons, use hr-cli report --blotter on the same journal.",
                )
                .small(),
            );
        }
    });

    ui.add_space(8.0);
    explainability_box(ui, m, &selected_symbol, selected_tf, chart_tf);

    ui.add_space(8.0);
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
    buy_fill_count: usize,

    sell_qty: f64,
    sell_notional: f64,
    sell_fill_count: usize,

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
            self.buy_fill_count = 0;
            self.sell_qty = 0.0;
            self.sell_notional = 0.0;
            self.sell_fill_count = 0;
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
        self.buy_fill_count += 1;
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
        self.sell_fill_count += 1;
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
        self.buy_fill_count = 0;
        self.sell_qty = 0.0;
        self.sell_notional = 0.0;
        self.sell_fill_count = 0;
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
    id: usize,
    entry_epoch: u64,
    exit_epoch: u64,
    entry_vwap: f64,
    exit_vwap: f64,
    entry_qty: f64,
    exit_qty: f64,
    buy_fill_count: usize,
    sell_fill_count: usize,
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
                    let id = out.len() + 1;
                    out.push(Trade {
                        id,
                        entry_epoch,
                        exit_epoch: f.epoch_secs,
                        entry_vwap: p.entry_vwap(),
                        exit_vwap: p.exit_vwap(),
                        entry_qty: p.buy_qty,
                        exit_qty: p.sell_qty,
                        buy_fill_count: p.buy_fill_count,
                        sell_fill_count: p.sell_fill_count,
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

#[derive(Debug, Clone, Copy)]
struct ConeQuickRead {
    center_upside_pct: f32,
    best_upside_pct: f32,
    width_ratio: f32,
}

fn cone_quick_read(p: &PatternTop) -> Option<ConeQuickRead> {
    Some(ConeQuickRead {
        center_upside_pct: p.target_cone_center_upside_pct()? as f32,
        best_upside_pct: p.target_cone_best_upside_pct()? as f32,
        width_ratio: p.target_cone_width_ratio()? as f32,
    })
}

fn cone_quality_label(width_ratio: f32) -> &'static str {
    if width_ratio <= 0.50 {
        "tight"
    } else if width_ratio <= 1.00 {
        "workable"
    } else if width_ratio <= 1.50 {
        "wide"
    } else {
        "very wide"
    }
}

fn cone_audit_banner(
    ui: &mut egui::Ui,
    pat: Option<&PatternTop>,
    intent: Option<&IntentStatus>,
    cfg: &DecisionConfig,
) {
    ui.group(|ui| {
        ui.label("Cone audit:");

        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "gate(require={} min_upside={:.2}% max_width={:.2})",
                yes_no(cfg.require_target_cone_for_entry),
                cfg.min_target_cone_upside_pct * 100.0,
                cfg.max_target_cone_width_ratio
            ));
        });

        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "anti_chase(guide<={:.0}bps remaining>={:.0}bps)",
                cfg.max_entry_dist_above_guide_bps, cfg.min_remaining_best_upside_bps
            ));
            if cfg.max_entry_dist_above_guide_bps <= 0.0
                && cfg.min_remaining_best_upside_bps <= 0.0
            {
                ui.label("(off)");
            }
        });

        if let Some(p) = pat {
            if let Some(c) = cone_quick_read(p) {
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Target cone:");
                    ui.label(format!(
                        "center={:.2}% | best={:.2}% | width={:.2} ({})",
                        c.center_upside_pct * 100.0,
                        c.best_upside_pct * 100.0,
                        c.width_ratio,
                        cone_quality_label(c.width_ratio)
                    ));
                });
            } else {
                ui.label("Target cone: none");
            }
        } else {
            ui.label("Target cone: no PatternDetail yet");
        }

        if let Some(i) = intent {
            if i.intent == "stand_down" {
                ui.label(format!("Decision: {}", i.reason));
            }
        }
    });

    ui.add_space(6.0);
}

fn explainability_box(
    ui: &mut egui::Ui,
    m: &UiModel,
    selected_symbol: &str,
    selected_tf: Timeframe,
    chart_tf: Timeframe,
) {
    ui.group(|ui| {
        ui.label("Pattern / regime truth (from engine events):");
        ui.add_space(6.0);

        ui.label("Chart semantics:");
        ui.monospace(format!(
            "selected_tf={} | chart_tf={} | triangles=fills",
            selected_tf.label(),
            chart_tf.label()
        ));

        if let Some(s) = m.symbol_status.get(selected_symbol) {
            ui.label(format!("Regime: {}", s.regime.label()));
            ui.label(format!(
                "Current top pattern/status: {} ({}) | conf {:.2} | tf={}",
                s.top_pattern,
                s.bias.label(),
                s.confidence,
                s.timeframe.label()
            ));
        } else {
            ui.label("No SymbolStatus yet.");
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label("Decision truth:");

        if let Some(intent) = &m.intent {
            ui.monospace(format!("Last intent: {} | {}", intent.intent, intent.reason));

            if let (Some(name), Some(tf), Some(bias), Some(conf)) = (
                intent.pattern_name.as_deref(),
                intent.pattern_timeframe,
                intent.pattern_bias,
                intent.pattern_confidence,
            ) {
                ui.monospace(format!(
                    "Last trade-driving basis: {} | tf={} | {} | conf {:.2}",
                    name,
                    tf.label(),
                    bias.label(),
                    conf
                ));
            }
        } else {
            ui.label("No IntentStatus yet.");
        }

        if let Some(action) = &m.action {
            ui.monospace(format!("Last action: {} | {}", action.action, action.detail));
        } else {
            ui.label("No ActionStatus yet.");
        }

        ui.add_space(8.0);
        if let Some(p) = &m.pattern_detail {
            ui.separator();
            ui.add_space(6.0);
            ui.label("Selected chart pattern detail:");
            ui.monospace(format!(
                "{} | tf={} | bias={} | conf={:.2}",
                p.name,
                p.timeframe.label(),
                p.bias.label(),
                p.confidence
            ));

            if let Some(c) = cone_quick_read(p) {
                ui.monospace(format!(
                    "cone | center={:.2}% | best={:.2}% | width={:.2} ({})",
                    c.center_upside_pct * 100.0,
                    c.best_upside_pct * 100.0,
                    c.width_ratio,
                    cone_quality_label(c.width_ratio)
                ));
            } else {
                ui.monospace("cone | none");
            }

            if let Some(intent) = &m.intent {
                if let (Some(name), Some(tf), Some(bias), Some(conf)) = (
                    intent.pattern_name.as_deref(),
                    intent.pattern_timeframe,
                    intent.pattern_bias,
                    intent.pattern_confidence,
                ) {
                    let differs = name != p.name
                        || tf != p.timeframe
                        || bias != p.bias
                        || (conf - p.confidence).abs() > 0.005;
                    if differs {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            "Current chart pattern detail differs from the last trade-driving basis. This can be normal in replay after the trade point has passed.",
                        );
                    }
                }
            }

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

fn fill_marker_title(f: &FillView) -> String {
    format!("{} fill #{}", f.side.label(), f.id)
}

fn fill_marker_detail_lines(f: &FillView) -> Vec<String> {
    vec![
        format!("symbol {}", f.symbol),
        format!("time {}", format_epoch_compact(f.epoch_secs)),
        format!("order #{}", f.order_id),
        format!("qty {}", format_qty(f.qty)),
        format!("price {}", format_price(f.price)),
    ]
}

fn trade_title(t: &Trade) -> String {
    format!("Trade T{}", t.id)
}

fn trade_detail_lines(t: &Trade) -> Vec<String> {
    let hold_s = t.exit_epoch.saturating_sub(t.entry_epoch);
    vec![
        format!(
            "entry {} @ {} qty {}",
            format_epoch_compact(t.entry_epoch),
            format_price(t.entry_vwap),
            format_qty(t.entry_qty)
        ),
        format!(
            "exit  {} @ {} qty {}",
            format_epoch_compact(t.exit_epoch),
            format_price(t.exit_vwap),
            format_qty(t.exit_qty)
        ),
        format!("hold {}", format_span_secs(hold_s)),
        format!("move {:+.1} bps", vwap_move_bps(t.entry_vwap, t.exit_vwap)),
        format!("realized pnl {:+.4}", t.pnl),
        format!("fills buy/sell = {}/{}", t.buy_fill_count, t.sell_fill_count),
    ]
}

fn format_span_secs(secs: u64) -> String {
    if secs >= 86_400 {
        let days = secs / 86_400;
        let rem = secs % 86_400;
        let hours = rem / 3_600;
        let mins = (rem % 3_600) / 60;
        format!("{}d {:02}h{:02}m", days, hours, mins)
    } else if secs >= 3_600 {
        let hours = secs / 3_600;
        let mins = (secs % 3_600) / 60;
        format!("{}h{:02}m", hours, mins)
    } else if secs >= 60 {
        let mins = secs / 60;
        let rem = secs % 60;
        format!("{}m{:02}s", mins, rem)
    } else {
        format!("{}s", secs)
    }
}

fn format_epoch_compact(ts: u64) -> String {
    let day = ts / 86_400;
    let sod = ts % 86_400;
    let h = sod / 3_600;
    let m = (sod % 3_600) / 60;
    let s = sod % 60;
    format!("d{} {:02}:{:02}:{:02}", day, h, m, s)
}

fn format_price(p: f64) -> String {
    let ap = p.abs();
    if ap >= 100.0 {
        format!("{:.2}", p)
    } else if ap >= 1.0 {
        format!("{:.4}", p)
    } else {
        format!("{:.6}", p)
    }
}

fn format_qty(qty: f64) -> String {
    let aq = qty.abs();
    if aq >= 1.0 {
        format!("{:.4}", qty)
    } else {
        format!("{:.6}", qty)
    }
}

fn vwap_move_bps(entry: f64, exit: f64) -> f64 {
    if entry.abs() < 1e-9 {
        0.0
    } else {
        ((exit - entry) / entry) * 10_000.0
    }
}

fn trade_pnl_color(pnl: f64) -> egui::Color32 {
    if pnl > 0.0 {
        egui::Color32::LIGHT_GREEN
    } else if pnl < 0.0 {
        egui::Color32::LIGHT_RED
    } else {
        egui::Color32::GRAY
    }
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}