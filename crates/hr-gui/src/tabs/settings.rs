// crates/hr-gui/src/tabs/settings.rs

use crate::model::UiModel;
use eframe::egui;
use hr_bus::EngineCommand;
use hr_core::{DecisionConfig, StrategyId, TradeFrequency};

fn yes_no(v: bool) -> &'static str {
    if v { "yes" } else { "no" }
}

pub fn settings_panel(ui: &mut egui::Ui, bus: &hr_bus::Bus, m: &mut UiModel) {
    ui.heading("Settings");
    ui.add_space(8.0);

    egui::ScrollArea::vertical()
        .id_source("settings_panel_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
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

                ui.horizontal(|ui| {
                    ui.label("Trade frequency:");
                    egui::ComboBox::from_id_source("decision_trade_frequency")
                        .selected_text(m.decision_cfg_draft.trade_frequency.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut m.decision_cfg_draft.trade_frequency,
                                TradeFrequency::Low,
                                "low",
                            );
                            ui.selectable_value(
                                &mut m.decision_cfg_draft.trade_frequency,
                                TradeFrequency::Medium,
                                "medium",
                            );
                            ui.selectable_value(
                                &mut m.decision_cfg_draft.trade_frequency,
                                TradeFrequency::High,
                                "high",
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

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label("Selective entry gates (target cone / expected profit)");
                ui.checkbox(
                    &mut m.decision_cfg_draft.require_target_cone_for_entry,
                    "Require target cone for fresh entries",
                );

                let mut expected_profit_floor_bps = m.decision_cfg_draft.expected_profit_floor_bps();
                if ui
                    .add(
                        egui::Slider::new(&mut expected_profit_floor_bps, 0.0..=1000.0)
                            .text("Expected profit floor (bps)")
                            .clamp_to_range(true),
                    )
                    .changed()
                {
                    m.decision_cfg_draft
                        .set_expected_profit_floor_bps(expected_profit_floor_bps);
                }

                ui.add(
                    egui::Slider::new(
                        &mut m.decision_cfg_draft.max_target_cone_width_ratio,
                        0.10..=3.00,
                    )
                    .text("Max target cone width ratio")
                    .clamp_to_range(true),
                );

                ui.monospace(format!(
                    "Floor: {:.0} bps = {:.2}% projected center upside. Smaller width ratio = tighter target band.",
                    m.decision_cfg_draft.expected_profit_floor_bps(),
                    m.decision_cfg_draft.min_target_cone_upside_pct * 100.0
                ));

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label("Anti-chase entry gates");
                ui.add(
                    egui::Slider::new(
                        &mut m.decision_cfg_draft.max_entry_dist_above_guide_bps,
                        0.0..=150.0,
                    )
                    .text("Max entry distance above guide (bps)")
                    .clamp_to_range(true),
                );
                ui.add(
                    egui::Slider::new(
                        &mut m.decision_cfg_draft.min_remaining_best_upside_bps,
                        0.0..=100.0,
                    )
                    .text("Min remaining best upside (bps)")
                    .clamp_to_range(true),
                );
                ui.monospace(
                    "Set either anti-chase slider to 0 to disable that specific gate. Lower guide distance and higher remaining-upside thresholds make entries more selective.",
                );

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

                    if ui.button("Throughput stress preset").clicked() {
                        let mut demo = DecisionConfig::default();
                        demo.strategy = StrategyId::RegimeSwitch;
                        demo.trade_frequency = TradeFrequency::High;
                        demo.enter_conf = 0.45;
                        demo.exit_conf = 0.55;
                        demo.trade_all = true;
                        demo.min_hold_secs = 15;
                        demo.throttle.min_intent_interval_secs = 1;
                        demo.throttle.cooldown_after_exit_secs = 8;
                        demo.throttle.cooldown_after_reject_secs = 2;
                        demo.require_target_cone_for_entry = false;
                        demo.set_expected_profit_floor_bps(25.0);
                        demo.max_target_cone_width_ratio = 1.50;
                        demo.max_entry_dist_above_guide_bps = 50.0;
                        demo.min_remaining_best_upside_bps = 8.0;
                        m.decision_cfg_draft = demo.sanitized();
                        m.mark_decision_cfg_dirty();
                    }

                    if ui.button("Selective intraday preset (50 bps floor)").clicked() {
                        let mut selective = DecisionConfig::default();
                        selective.strategy = StrategyId::RegimeSwitch;
                        selective.trade_frequency = TradeFrequency::Medium;
                        selective.enter_conf = 0.50;
                        selective.exit_conf = 0.46;
                        selective.trade_all = true;
                        selective.min_hold_secs = 45;
                        selective.throttle.min_intent_interval_secs = 6;
                        selective.throttle.cooldown_after_exit_secs = 24;
                        selective.throttle.cooldown_after_reject_secs = 10;
                        selective.require_target_cone_for_entry = true;
                        selective.set_expected_profit_floor_bps(50.0);
                        selective.max_target_cone_width_ratio = 1.10;
                        selective.max_entry_dist_above_guide_bps = 35.0;
                        selective.min_remaining_best_upside_bps = 18.0;
                        m.decision_cfg_draft = selective.sanitized();
                        m.mark_decision_cfg_dirty();
                    }
                });

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label("Applied (engine truth):");
                ui.monospace(format!(
                    "strategy={}  trade_freq={}  enter={:.2}  exit={:.2}  trade_all={}  min_hold={}s",
                    m.decision_cfg.strategy.label(),
                    m.decision_cfg.trade_frequency.label(),
                    m.decision_cfg.enter_conf,
                    m.decision_cfg.exit_conf,
                    m.decision_cfg.trade_all,
                    m.decision_cfg.min_hold_secs,
                ));
                ui.monospace(format!(
                    "throttle(min_intent={}s exit_cd={}s reject_cd={}s)  cone(required={} floor={:.0}bps/{:.2}% max_width={:.2})",
                    m.decision_cfg.throttle.min_intent_interval_secs,
                    m.decision_cfg.throttle.cooldown_after_exit_secs,
                    m.decision_cfg.throttle.cooldown_after_reject_secs,
                    yes_no(m.decision_cfg.require_target_cone_for_entry),
                    m.decision_cfg.expected_profit_floor_bps(),
                    m.decision_cfg.min_target_cone_upside_pct * 100.0,
                    m.decision_cfg.max_target_cone_width_ratio
                ));
                ui.monospace(format!(
                    "anti_chase(guide<={:.0}bps remain>={:.0}bps)",
                    m.decision_cfg.max_entry_dist_above_guide_bps,
                    m.decision_cfg.min_remaining_best_upside_bps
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

            ui.add_space(8.0);
        });
}