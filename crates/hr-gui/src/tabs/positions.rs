// crates/hr-gui/src/tabs/positions.rs

use crate::model::UiModel;
use eframe::egui;
use hr_core::PatternTop;

pub fn positions_panel(ui: &mut egui::Ui, m: &UiModel) {
    ui.heading("Position");
    ui.add_space(6.0);

    if let Some(p) = &m.position {
        ui.label(format!("Symbol: {}", p.symbol));
        ui.label(format!("Qty: {:.4}", p.qty));
        ui.label(format!("Avg: {:.2}", p.avg_price));
        ui.label(format!("Mark: {:.2}", p.mark_price));
        ui.separator();
        ui.strong(format!("uPnL: {:.2}", p.unrealized_pnl));
    } else {
        ui.label(format!("Symbol: {}", m.selected_symbol));
        if m.is_replay_mode() && m.selected_symbol_has_any_replay_context() {
            ui.monospace("Flat / no active position snapshot for this symbol in replay.");
        } else {
            ui.monospace("No position yet…");
        }
    }

    ui.add_space(10.0);

    ui.heading("Last intent");
    if let Some(i) = &m.intent {
        ui.label(format!("{}: {}", i.intent, i.reason));

        if let (Some(name), Some(tf), Some(bias), Some(conf)) = (
            i.pattern_name.as_deref(),
            i.pattern_timeframe,
            i.pattern_bias,
            i.pattern_confidence,
        ) {
            ui.monospace(format!(
                "based on: {} | tf={} | {} | conf {:.2}",
                name,
                tf.label(),
                bias.label(),
                conf
            ));
        }

        if let Some(pat) = m.selected_pattern_detail() {
            if let Some(c) = cone_quick_read(pat) {
                ui.monospace(format!(
                    "current chart cone: center={:.2}% | best={:.2}% | width={:.2} ({})",
                    c.center_upside_pct * 100.0,
                    c.best_upside_pct * 100.0,
                    c.width_ratio,
                    cone_quality_label(c.width_ratio)
                ));
            }

            if let (Some(name), Some(tf), Some(bias), Some(conf)) = (
                i.pattern_name.as_deref(),
                i.pattern_timeframe,
                i.pattern_bias,
                i.pattern_confidence,
            ) {
                let differs = name != pat.name
                    || tf != pat.timeframe
                    || bias != pat.bias
                    || (conf - pat.confidence).abs() > 0.005;
                if differs {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        "Current selected chart pattern differs from the last trade-driving basis. In replay this is often normal because the market context has moved on from the trade point.",
                    );
                }
            }
        }
    } else if m.is_replay_mode() && m.selected_symbol_has_any_replay_context() {
        ui.monospace("No intent snapshot captured for this symbol in this replay yet.");
        ui.small(
            "Usually this means the symbol was watched or charted in the journal, but no intent was emitted for the selected snapshot window.",
        );
    } else {
        ui.monospace("—");
    }

    ui.add_space(6.0);
    ui.heading("Last action");
    if let Some(a) = &m.action {
        ui.label(format!("{}: {}", a.action, a.detail));
    } else if m.is_replay_mode() && m.selected_symbol_has_any_replay_context() {
        ui.monospace("No action snapshot captured for this symbol in this replay yet.");
    } else {
        ui.monospace("—");
    }

    ui.add_space(6.0);
    ui.heading("Last exec plan");
    if let Some(p) = &m.exec_plan {
        ui.monospace(format!(
            "t={} | ord #{} | kind={} | {} {} {:.4} | qty_src={}",
            p.epoch_secs,
            p.order_id,
            p.kind,
            p.order_type.label(),
            p.side.label(),
            p.qty,
            p.qty_src.clone().unwrap_or_else(|| "?".to_string())
        ));
        ui.label(format!("intent: {}", p.intent_reason));
        ui.label(format!("risk: {}", p.risk_reason));
        ui.label(format!("exec: {}", p.exec_reason));
    } else if m.is_replay_mode() && m.selected_symbol_has_any_replay_context() {
        ui.monospace("No order plan was captured for this symbol in this replay yet.");
    } else {
        ui.monospace("—");
    }

    ui.add_space(6.0);
    ui.heading("Last fill");
    if let Some(f) = m.fills.front() {
        ui.label(format!(
            "{}: {} {:.4} @ {:.2} (ord #{}, fill #{})",
            f.symbol,
            f.side.label(),
            f.qty,
            f.price,
            f.order_id,
            f.id
        ));
        ui.monospace(format!("t={}", f.epoch_secs));
    } else if m.is_replay_mode() && m.selected_symbol_has_any_replay_context() {
        ui.monospace("No fill was captured for this symbol in this replay.");
        ui.small("This usually means the bot never placed or completed a trade for the selected symbol in that journal.");
    } else {
        ui.monospace("—");
    }
}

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
