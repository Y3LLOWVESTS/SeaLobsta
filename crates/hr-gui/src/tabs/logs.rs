use crate::model::UiModel;
use eframe::egui;
use hr_core::LogLevel;

pub fn logs_panel(ui: &mut egui::Ui, m: &mut UiModel) {
    if m.is_replay_mode() {
        replay_hydration_banner(ui, m);
        ui.add_space(6.0);
    }

    ui.horizontal(|ui| {
        ui.heading("Event log");
        ui.separator();

        ui.label("Min level:");
        level_combo(ui, &mut m.filters.level_min);

        ui.separator();
        ui.label("Symbol filter:");
        let mut sym = m.filters.symbol.clone().unwrap_or_default();
        ui.text_edit_singleline(&mut sym);
        m.filters.symbol = if sym.trim().is_empty() {
            None
        } else {
            Some(sym.trim().to_string())
        };

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Clear").clicked() {
                m.logs.clear();
            }
        });
    });

    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .max_height(150.0)
        .show(ui, |ui| {
            for le in m.logs.iter() {
                if le.rank() < m.filters.level_min.rank() {
                    continue;
                }
                if let Some(fsym) = &m.filters.symbol {
                    if le.symbol.as_deref() != Some(fsym.as_str()) {
                        continue;
                    }
                }

                ui.horizontal(|ui| {
                    ui.monospace(format!("{}", le.epoch_secs));
                    ui.monospace(le.level.label());
                    if let Some(sym) = &le.symbol {
                        ui.strong(sym);
                    }
                    ui.label(&le.message);
                });
            }
        });
}

pub fn logs_panel_main(ui: &mut egui::Ui, m: &mut UiModel) {
    ui.heading("Logs (full)");
    ui.add_space(8.0);

    if m.is_replay_mode() {
        replay_hydration_banner(ui, m);
        ui.add_space(8.0);
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        for le in m.logs.iter() {
            ui.horizontal(|ui| {
                ui.monospace(format!("{}", le.epoch_secs));
                ui.monospace(le.level.label());
                if let Some(sym) = &le.symbol {
                    ui.strong(sym);
                }
                ui.label(&le.message);
            });
        }
    });
}

fn replay_hydration_banner(ui: &mut egui::Ui, m: &UiModel) {
    ui.group(|ui| {
        ui.label(format!(
            "Replay hydration: symbols={} | selected={} | base_candles={} | status={} | detail={}",
            m.replay_symbol_count(),
            m.selected_symbol,
            m.replay_base_candle_count_for(&m.selected_symbol),
            yes_no(m.selected_symbol_has_status()),
            yes_no(m.selected_symbol_has_detail())
        ));
    });
}

fn level_combo(ui: &mut egui::Ui, lvl: &mut LogLevel) {
    egui::ComboBox::from_id_source("level_combo")
        .selected_text(lvl.label())
        .show_ui(ui, |ui| {
            ui.selectable_value(lvl, LogLevel::Trace, LogLevel::Trace.label());
            ui.selectable_value(lvl, LogLevel::Info, LogLevel::Info.label());
            ui.selectable_value(lvl, LogLevel::Warn, LogLevel::Warn.label());
            ui.selectable_value(lvl, LogLevel::Error, LogLevel::Error.label());
        });
}

fn yes_no(v: bool) -> &'static str {
    if v { "yes" } else { "no" }
}