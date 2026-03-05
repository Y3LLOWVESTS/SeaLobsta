// crates/hr-gui/src/tabs/positions.rs

use crate::model::UiModel;
use eframe::egui;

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
        ui.monospace("No position yet…");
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
    } else {
        ui.monospace("—");
    }

    ui.add_space(6.0);
    ui.heading("Last action");
    if let Some(a) = &m.action {
        ui.label(format!("{}: {}", a.action, a.detail));
    } else {
        ui.monospace("—");
    }

    ui.add_space(6.0);
    ui.heading("Last exec plan");
    if let Some(p) = &m.exec_plan {
        ui.monospace(format!(
            "t={} | ord #{} | {} {} {:.4} | qty_src={} | exec={}",
            p.epoch_secs,
            p.order_id,
            p.order_type.label(),
            p.side.label(),
            p.qty,
            p.qty_src.clone().unwrap_or_else(|| "?".to_string()),
            p.exec_reason
        ));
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
    } else {
        ui.monospace("—");
    }
}