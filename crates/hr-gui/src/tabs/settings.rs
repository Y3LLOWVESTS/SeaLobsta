// crates/hr-gui/src/tabs/settings.rs

use crate::model::UiModel;
use eframe::egui;
use hr_bus::EngineCommand;
use hr_core::{DecisionConfig, StrategyId};

pub fn settings_panel(ui: &mut egui::Ui, bus: &hr_bus::Bus, m: &mut UiModel) {
    ui.heading("Settings");
    ui.add_space(8.0);

    ui.group(|ui| {
        ui.label("Decision Config (operator-editable, journaled, replayable)");
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("Strategy:");
            egui::ComboBox::from_id_source("decision_strategy")
                .selected_text(m.decision_cfg_draft.strategy.label())
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut m.decision_cfg_draft.strategy,
                        StrategyId::Baseline,
                        "baseline",
                    );
                    ui.selectable_value(
                        &mut m.decision_cfg_draft.strategy,
                        StrategyId::RegimeSwitch,
                        "regime_switch",
                    );
                });
        });

        ui.checkbox(&mut m.decision_cfg_draft.trade_all, "Trade all symbols (scan/watchlist)");

        ui.add_space(6.0);

        ui.add(
            egui::Slider::new(&mut m.decision_cfg_draft.enter_conf, 0.10..=0.98)
                .text("Enter confidence")
                .clamp_to_range(true),
        );
        ui.add(
            egui::Slider::new(&mut m.decision_cfg_draft.exit_conf, 0.10..=0.98)
                .text("Exit confidence")
                .clamp_to_range(true),
        );

        ui.add_space(6.0);

        ui.add(
            egui::Slider::new(&mut m.decision_cfg_draft.min_hold_secs, 0..=300)
                .text("Min hold (secs)")
                .clamp_to_range(true),
        );
        ui.monospace("Prevents instant entry+exit churn (especially in dense backtests).");

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);

        ui.label("Throughput / cooldown knobs (per symbol)");
        ui.add(
            egui::Slider::new(
                &mut m.decision_cfg_draft.throttle.min_intent_interval_secs,
                0..=60,
            )
            .text("Min seconds between intents")
            .clamp_to_range(true),
        );
        ui.add(
            egui::Slider::new(
                &mut m.decision_cfg_draft.throttle.cooldown_after_exit_secs,
                0..=300,
            )
            .text("Cooldown after exit (secs)")
            .clamp_to_range(true),
        );
        ui.add(
            egui::Slider::new(
                &mut m.decision_cfg_draft.throttle.cooldown_after_reject_secs,
                0..=120,
            )
            .text("Cooldown after reject (secs)")
            .clamp_to_range(true),
        );
        ui.monospace("Tip: set cooldowns lower to generate more closed trades during evaluation runs.");

        // sanitize any weirdness
        m.decision_cfg_draft = m.decision_cfg_draft.clone().sanitized();
        m.mark_decision_cfg_dirty();

        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let apply_enabled = m.decision_cfg_dirty;

            if ui
                .add_enabled(apply_enabled, egui::Button::new("Apply"))
                .clicked()
            {
                let cfg = m.decision_cfg_draft.clone().sanitized();
                bus.publish_cmd(EngineCommand::SetDecisionConfig(cfg));
                // engine will echo back DecisionConfig event; until then keep draft as-is
                m.decision_cfg_dirty = false;
            }

            if ui.button("Reset").clicked() {
                m.reset_decision_cfg_draft();
            }

            if ui.button("Demo preset (more trades)").clicked() {
                let mut demo = DecisionConfig::default();
                demo.strategy = StrategyId::RegimeSwitch;
                demo.enter_conf = 0.45;
                demo.exit_conf = 0.55;
                demo.trade_all = true;
                demo.min_hold_secs = 20;
                demo.throttle.min_intent_interval_secs = 1;
                demo.throttle.cooldown_after_exit_secs = 8;
                demo.throttle.cooldown_after_reject_secs = 2;
                m.decision_cfg_draft = demo.sanitized();
                m.mark_decision_cfg_dirty();
            }
        });

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);

        ui.label("Applied (engine truth):");
        ui.monospace(format!(
            "strategy={}  enter={:.2}  exit={:.2}  trade_all={}  min_hold={}s  throttle(min_intent={}s exit_cd={}s reject_cd={}s)",
            m.decision_cfg.strategy.label(),
            m.decision_cfg.enter_conf,
            m.decision_cfg.exit_conf,
            m.decision_cfg.trade_all,
            m.decision_cfg.min_hold_secs,
            m.decision_cfg.throttle.min_intent_interval_secs,
            m.decision_cfg.throttle.cooldown_after_exit_secs,
            m.decision_cfg.throttle.cooldown_after_reject_secs
        ));

        if m.decision_cfg_dirty {
            ui.colored_label(
                egui::Color32::YELLOW,
                "Draft differs from applied. Click Apply to send to engine.",
            );
        }
    });

    ui.add_space(10.0);

    ui.group(|ui| {
        ui.label("Operator flags (current):");
        ui.separator();
        ui.label(format!("Entries disabled: {}", m.bot.entries_disabled));
        ui.label(format!("Cancel-All armed: {}", m.bot.cancel_all_armed));
        ui.label(format!("Flatten armed: {}", m.bot.flatten_armed));
        ui.label(format!(
            "Pause: {}",
            m.bot
                .pause_until_epoch_secs
                .map(|x| x.to_string())
                .unwrap_or_else(|| "none".to_string())
        ));
    });
}