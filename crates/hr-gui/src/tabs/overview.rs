use crate::model::UiModel;
use eframe::egui;
use hr_core::{PatternOverlay, PatternOverlayKind, PatternTop};

pub fn overview_panel(ui: &mut egui::Ui, m: &UiModel) {
    ui.heading("What the bot sees");
    ui.add_space(8.0);

    let chart_tf = if m.chart_use_pattern_timeframe {
        m.selected_pattern_detail()
            .map(|p| p.timeframe)
            .unwrap_or(m.selected_timeframe)
    } else {
        m.selected_timeframe
    };

    ui.horizontal_wrapped(|ui| {
        ui.label("Selected:");
        ui.strong(&m.selected_symbol);
        ui.separator();
        ui.label("UI TF:");
        ui.strong(m.selected_timeframe.label());
        ui.separator();
        ui.label("Chart TF:");
        if chart_tf != m.selected_timeframe {
            ui.strong(format!("{} (pattern)", chart_tf.label()));
        } else {
            ui.strong(format!("{} (selected)", chart_tf.label()));
        }
    });

    if m.is_replay_mode() {
        ui.add_space(6.0);
        ui.group(|ui| {
            ui.label(format!(
                "Replay hydration: symbols={} | selected base candles={} | status={} | detail={}",
                m.replay_symbol_count(),
                m.replay_base_candle_count_for(&m.selected_symbol),
                yes_no(m.selected_symbol_has_status()),
                yes_no(m.selected_symbol_has_detail())
            ));
        });
    }

    ui.add_space(8.0);

    ui.group(|ui| {
        ui.label("Semantics:");
        ui.add_space(4.0);

        if let Some(s) = m.selected_symbol_status() {
            ui.monospace(format!(
                "current top pattern/status: {} | tf={} | {} | conf {:.2}",
                s.top_pattern,
                s.timeframe.label(),
                s.bias.label(),
                s.confidence
            ));
        } else {
            ui.monospace("current top pattern/status: —");
        }

        if let Some(d) = m.selected_pattern_detail() {
            ui.monospace(format!(
                "selected chart detail: {} | tf={} | {} | conf {:.2}",
                d.name,
                d.timeframe.label(),
                d.bias.label(),
                d.confidence
            ));
        } else {
            ui.monospace("selected chart detail: —");
        }

        if let Some(i) = &m.intent {
            if let (Some(name), Some(tf), Some(bias), Some(conf)) = (
                i.pattern_name.as_deref(),
                i.pattern_timeframe,
                i.pattern_bias,
                i.pattern_confidence,
            ) {
                ui.monospace(format!(
                    "last trade-driving basis: {} | tf={} | {} | conf {:.2}",
                    name,
                    tf.label(),
                    bias.label(),
                    conf
                ));
            } else {
                ui.monospace("last trade-driving basis: intent exists, but no pattern snapshot was captured");
            }
        } else {
            ui.monospace("last trade-driving basis: —");
        }

        if let (Some(d), Some(i)) = (m.selected_pattern_detail(), &m.intent) {
            if let (Some(name), Some(tf), Some(bias), Some(conf)) = (
                i.pattern_name.as_deref(),
                i.pattern_timeframe,
                i.pattern_bias,
                i.pattern_confidence,
            ) {
                let differs = name != d.name
                    || tf != d.timeframe
                    || bias != d.bias
                    || (conf - d.confidence).abs() > 0.005;
                if differs {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        "Current chart detail differs from the last trade-driving basis. In replay this is often normal because the chart has moved beyond the trade point.",
                    );
                }
            }
        }
    });

    ui.add_space(8.0);

    if let Some(s) = m.selected_symbol_status() {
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
    } else if let Some(d) = m.selected_pattern_detail() {
        ui.group(|ui| {
            ui.label("No SymbolStatus snapshot yet — using PatternDetail fallback.");
            ui.label(format!(
                "Pattern: {}  | Bias: {}  | Confidence: {:.2}  | tf={}",
                d.name,
                d.bias.label(),
                d.confidence,
                d.timeframe.label()
            ));
            if m.selected_symbol_has_replay_candles() {
                ui.label(format!(
                    "Replay candles available: {} base bars",
                    m.replay_base_candle_count_for(&m.selected_symbol)
                ));
            }
        });
    } else if m.is_replay_mode() && m.selected_symbol_has_replay_candles() {
        ui.group(|ui| {
            ui.label("Replay candles are loaded for the selected symbol.");
            ui.label("Waiting for SymbolStatus / PatternDetail snapshots for richer truth surfaces.");
            ui.label(format!(
                "Base candles available: {}",
                m.replay_base_candle_count_for(&m.selected_symbol)
            ));
        });
    } else {
        ui.monospace("No symbol status yet…");
    }

    ui.add_space(10.0);

    ui.heading("Decision truth");
    ui.add_space(6.0);

    ui.group(|ui| {
        if let Some(intent) = &m.intent {
            ui.label(format!("Last intent: {}", intent.intent));
            ui.label(format!("Reason: {}", intent.reason));
        } else {
            ui.label("Last intent: —");
        }

        ui.add_space(6.0);

        if let Some(action) = &m.action {
            ui.label(format!("Last action: {}", action.action));
            ui.label(format!("Detail: {}", action.detail));
        } else {
            ui.label("Last action: —");
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);

        ui.label(format!(
            "Cone gate config: require={} | min_upside={:.2}% | max_width={:.2}",
            yes_no(m.decision_cfg.require_target_cone_for_entry),
            m.decision_cfg.min_target_cone_upside_pct * 100.0,
            m.decision_cfg.max_target_cone_width_ratio
        ));
    });

    ui.add_space(10.0);

    ui.heading("Why trace");
    ui.add_space(6.0);

    if let Some(d) = m.selected_pattern_detail() {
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
                ui.label(format!("Target: {t}"));
            }

            if let Some(c) = cone_quick_read(d) {
                ui.label(format!(
                    "Target cone: center={:.2}% | best={:.2}% | width={:.2} ({})",
                    c.center_upside_pct * 100.0,
                    c.best_upside_pct * 100.0,
                    c.width_ratio,
                    cone_quality_label(c.width_ratio)
                ));
            } else {
                ui.label("Target cone: none");
            }

            // Structured overlay quick-read (new contract)
            let mut lvl = 0usize;
            let mut guide = 0usize;
            let mut inv = 0usize;
            let mut tgt = 0usize;
            let mut cones = 0usize;

            for o in &d.overlays {
                match o.kind() {
                    PatternOverlayKind::Level => lvl += 1,
                    PatternOverlayKind::Guide => guide += 1,
                    PatternOverlayKind::Invalidation => inv += 1,
                    PatternOverlayKind::Target => tgt += 1,
                }

                if matches!(o, PatternOverlay::Cone { .. }) {
                    cones += 1;
                }
            }

            ui.label(format!(
                "Structured overlays: {} (L:{} G:{} INV:{} TGT:{} CONE:{})",
                d.overlays.len(),
                lvl,
                guide,
                inv,
                tgt,
                cones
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
    } else if m.is_replay_mode() && m.selected_symbol_has_replay_candles() {
        ui.monospace("Replay candles exist, but no PatternDetail snapshot has arrived yet.");
    } else {
        ui.monospace("No pattern detail yet… (synthetic feed will fill this in)");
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

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}
