// crates/hr-gui/src/tabs/overview.rs

use crate::model::UiModel;
use eframe::egui;
use hr_core::PatternOverlayKind;

pub fn overview_panel(ui: &mut egui::Ui, m: &UiModel) {
    ui.heading("What the bot sees");
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.label("Selected:");
        ui.strong(&m.selected_symbol);
        ui.separator();
        ui.label("Timeframe:");
        ui.strong(m.selected_timeframe.label());
    });

    ui.add_space(8.0);

    if let Some(s) = m.symbol_status.get(&m.selected_symbol) {
        ui.group(|ui| {
            ui.label(format!("Regime: {}  (tf={})", s.regime.label(), s.timeframe.label()));
            ui.label(format!(
                "Top Pattern: {}  | Bias: {}  | Confidence: {:.2}",
                s.top_pattern,
                s.bias.label(),
                s.confidence
            ));
            ui.label(format!("Updated: {}s ago", s.updated_ago_secs));
        });
    } else {
        ui.monospace("No symbol status yet…");
    }

    ui.add_space(10.0);

    ui.heading("Why trace");
    ui.add_space(6.0);

    if let Some(d) = &m.pattern_detail {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.strong(&d.name);
                ui.separator();
                ui.label("tf:");
                ui.strong(d.timeframe.label());
                ui.separator();
                ui.label("bias:");
                ui.strong(d.bias.label());
                ui.separator();
                ui.label(format!("conf: {:.2}", d.confidence));
            });

            if let Some(inv) = &d.invalidation_hint {
                ui.label(format!("Invalidation: {inv}"));
            }
            if let Some(t) = &d.target_hint {
                ui.label(t);
            }

            // Structured overlay quick-read (new contract)
            let mut lvl = 0usize;
            let mut guide = 0usize;
            let mut inv = 0usize;
            let mut tgt = 0usize;
            for o in &d.overlays {
                match o.kind() {
                    PatternOverlayKind::Level => lvl += 1,
                    PatternOverlayKind::Guide => guide += 1,
                    PatternOverlayKind::Invalidation => inv += 1,
                    PatternOverlayKind::Target => tgt += 1,
                }
            }
            ui.label(format!(
                "Structured overlays: {} (L:{} G:{} INV:{} TGT:{})",
                d.overlays.len(),
                lvl,
                guide,
                inv,
                tgt
            ));

            ui.separator();
            for p in &d.why {
                ui.horizontal(|ui| {
                    ui.monospace(format!("{:+.2}", p.weight));
                    ui.strong(&p.short);
                });
                ui.label(&p.detail);
                ui.add_space(4.0);
            }
        });
    } else {
        ui.monospace("No pattern detail yet… (synthetic feed will fill this in)");
    }
}