// crates/hr-gui/src/tabs/orders.rs
use crate::model::UiModel;
use eframe::egui;

pub fn orders_panel(ui: &mut egui::Ui, m: &UiModel) {
    ui.heading("Orders");
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label("Selected:");
        ui.monospace(&m.selected_symbol);
        ui.separator();
        ui.label("Open orders:");
        ui.monospace(format!("{}", m.orders.len()));
        ui.separator();
        ui.label("Recent fills:");
        ui.monospace(format!("{}", m.fills.len()));
    });

    ui.add_space(8.0);

    ui.group(|ui| {
        ui.label("Open Orders (SIM)");
        ui.add_space(4.0);

        if m.orders.is_empty() {
            ui.label("No open orders.");
        } else {
            // IMPORTANT: unique ID per scroll area to avoid egui ID collisions
            egui::ScrollArea::vertical()
                .id_source("orders_open_scroll")
                .max_height(160.0)
                .show(ui, |ui| {
                    for o in &m.orders {
                        ui.horizontal(|ui| {
                            ui.monospace(format!("#{}", o.id));
                            ui.separator();
                            ui.monospace(o.side.label());
                            ui.separator();
                            ui.monospace(o.order_type.label());
                            ui.separator();
                            ui.monospace(format!("qty={:.4}", o.qty));
                            ui.separator();
                            ui.monospace(o.status.label());
                        });
                    }
                });
        }
    });

    ui.add_space(10.0);

    ui.group(|ui| {
        ui.label("Recent Fills (SIM)");
        ui.add_space(4.0);

        if m.fills.is_empty() {
            ui.label("No fills yet.");
        } else {
            // IMPORTANT: different unique ID from open-orders scroll area
            egui::ScrollArea::vertical()
                .id_source("orders_fills_scroll")
                .max_height(200.0)
                .show(ui, |ui| {
                    for f in m.fills.iter() {
                        ui.horizontal(|ui| {
                            ui.monospace(format!("fill#{}", f.id));
                            ui.separator();
                            ui.monospace(format!("ord#{}", f.order_id));
                            ui.separator();
                            ui.monospace(f.side.label());
                            ui.separator();
                            ui.monospace(format!("{:.4} @ {:.2}", f.qty, f.price));
                        });
                    }
                });
        }
    });

    ui.add_space(8.0);

    if let Some(a) = &m.action {
        ui.monospace(format!("Last action: {} → {}", a.symbol, a.detail));
    }
}