use crate::model::UiModel;
use eframe::egui;
use hr_bus::{Bus, EngineCommand};
use hr_core::{BotState, BotStatus, Timeframe};

fn is_replay_mode() -> bool {
    std::env::var("HOODRUNNER_REPLAY")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

pub fn top_status_row(ui: &mut egui::Ui, bot: &BotStatus) {
    let replay = is_replay_mode();

    ui.horizontal(|ui| {
        // LEFT: normal flow
        ui.heading("SeaLobsta");
        ui.separator();

        if replay {
            ui.label("Playback:");
            ui.strong("REPLAY");
            ui.separator();

            // What the journal was originally captured from
            ui.label("Captured:");
            ui.strong(bot.mode.label());
        } else {
            ui.label("Mode:");
            ui.strong(bot.mode.label());
        }

        ui.separator();
        ui.label("State:");

        if bot.state == BotState::Cooldown {
            if let (Some(sym), Some(secs)) = (&bot.cooldown_symbol, bot.cooldown_remaining_secs) {
                ui.strong(format!("Cooldown ({secs}s)"));
                ui.monospace(sym);
            } else {
                ui.strong(bot.state.label());
            }
        } else {
            ui.strong(bot.state.label());
        }

        ui.separator();
        ui.label("Health:");
        ui.strong(bot.health.label());

        ui.separator();
        ui.label(format!("Uptime: {}s", bot.uptime_secs));

        // RIGHT: allocate remaining space and render right-to-left inside it
        let avail = ui.available_size_before_wrap();
        ui.allocate_ui_with_layout(
            avail,
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if let (Some(pct), Some(abs)) = (bot.day_pnl_pct, bot.day_pnl_abs) {
                    let color = if pct >= 0.0 {
                        egui::Color32::from_rgb(80, 220, 120)
                    } else {
                        egui::Color32::from_rgb(230, 80, 80)
                    };

                    // a little padding from the edge
                    ui.add_space(6.0);

                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{pct:+.2}%"))
                                .color(color)
                                .strong()
                                .size(22.0),
                        );
                        ui.label(egui::RichText::new(format!("${abs:+.2}")).color(color));
                    });
                }
            },
        );
    });
}

pub fn kill_switch_row(ui: &mut egui::Ui, bus: &Bus, bot: &BotStatus) {
    // In replay mode, these commands don't do anything useful (no live engine),
    // but leaving them enabled is harmless. If you want, we can disable them in REPLAY.
    ui.horizontal(|ui| {
        let mut entries = bot.entries_disabled;
        if ui.checkbox(&mut entries, "Disable entries").changed() {
            bus.publish_cmd(EngineCommand::SetEntriesDisabled(entries));
        }

        let mut cancel = bot.cancel_all_armed;
        if ui.checkbox(&mut cancel, "Cancel all (arm)").changed() {
            bus.publish_cmd(EngineCommand::ArmCancelAll(cancel));
        }

        let mut flatten = bot.flatten_armed;
        if ui.checkbox(&mut flatten, "Flatten (arm)").changed() {
            bus.publish_cmd(EngineCommand::ArmFlatten(flatten));
        }

        ui.separator();

        if ui.button("Pause 5m").clicked() {
            bus.publish_cmd(EngineCommand::PauseForSecs(5 * 60));
        }
        if ui.button("Pause 15m").clicked() {
            bus.publish_cmd(EngineCommand::PauseForSecs(15 * 60));
        }
        if ui.button("Clear pause").clicked() {
            bus.publish_cmd(EngineCommand::ClearPause);
        }
    });
}

pub fn symbol_picker(ui: &mut egui::Ui, bus: &Bus, m: &mut UiModel) {
    ui.label("Click a symbol:");
    ui.add_space(6.0);

    if m.symbols.is_empty() {
        if m.is_replay_mode() {
            ui.monospace("Waiting for replay hydration…");
        } else {
            ui.monospace("No symbols yet…");
        }
    }

    if m.is_replay_mode() {
        ui.small("Replay badges: I=intent  A=action  P=plan  F=fills");
        ui.add_space(4.0);
    }

    let mut clicked_symbol: Option<String> = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        for sym in &m.symbols {
            let status = m.symbol_status.get(sym);
            let detail = m.pattern_detail_by_symbol.get(sym);

            // Watchlist indicator: [OL] means this symbol's latest PatternTop includes structured overlays.
            let has_ol = detail.map(|d| !d.overlays.is_empty()).unwrap_or(false);
            let ol_tag = if has_ol { " [OL]" } else { "" };

            let replay_badges = if m.is_replay_mode() {
                m.replay_badges_for(sym)
            } else {
                String::new()
            };

            let sym_label = if replay_badges.is_empty() {
                sym.clone()
            } else {
                format!("{sym} [{replay_badges}]")
            };

            let label = if let Some(st) = status {
                format!(
                    "{} | {}{} | {} | {:.2} ({})",
                    sym_label,
                    st.top_pattern,
                    ol_tag,
                    st.regime.label(),
                    st.confidence,
                    st.timeframe.label()
                )
            } else if let Some(d) = detail {
                format!(
                    "{} | {}{} | {} | {:.2} ({})",
                    sym_label,
                    d.name,
                    ol_tag,
                    d.bias.label(),
                    d.confidence,
                    d.timeframe.label()
                )
            } else if m.has_replay_candles_for(sym) {
                format!(
                    "{} | replay candles | {} bars",
                    sym_label,
                    m.replay_base_candle_count_for(sym)
                )
            } else {
                format!("{sym_label} | …")
            };

            let selected = *sym == m.selected_symbol;
            let mut resp = ui.selectable_label(selected, label);

            if m.is_replay_mode() && !replay_badges.is_empty() {
                resp = resp.on_hover_text(
                    "Replay badges:\nI = intent captured\nA = action captured\nP = exec plan captured\nF = fills captured",
                );
            }

            if resp.clicked() {
                clicked_symbol = Some(sym.clone());
            }
        }
    });

    if let Some(sym) = clicked_symbol {
        m.set_selected_symbol(sym.clone());
        bus.publish_cmd(EngineCommand::SelectSymbol(sym));
    }

    ui.add_space(10.0);
    ui.label("Timeframe:");

    let mut tf_label = m.selected_timeframe.label().to_string();
    egui::ComboBox::from_id_source("tf_combo")
        .selected_text(&tf_label)
        .show_ui(ui, |ui| {
            for tf in Timeframe::ALL {
                ui.selectable_value(&mut tf_label, tf.label().to_string(), tf.label());
            }
        });

    if let Some(tf) = parse_timeframe_label(&tf_label) {
        if tf != m.selected_timeframe {
            m.set_selected_timeframe(tf);
            bus.publish_cmd(EngineCommand::SelectTimeframe(tf.label().to_string()));
        }
    }
}

fn parse_timeframe_label(s: &str) -> Option<Timeframe> {
    match s {
        "15s" => Some(Timeframe::S15),
        "1m" => Some(Timeframe::M1),
        "5m" => Some(Timeframe::M5),
        "15m" => Some(Timeframe::M15),
        "1h" => Some(Timeframe::H1),
        "4h" => Some(Timeframe::H4),
        "1d" => Some(Timeframe::D1),
        _ => None,
    }
}