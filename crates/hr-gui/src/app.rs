// crates/hr-gui/src/app.rs

use crate::model::UiModel;
use crate::tabs::{Tab, Tabs};
use crate::widgets;
use eframe::egui;
use hr_bus::Bus;

pub struct HoodRunnerApp {
    bus: Bus,
    model: UiModel,
    tabs: Tabs,
}

impl HoodRunnerApp {
    pub fn new(_cc: &eframe::CreationContext<'_>, bus: Bus) -> Self {
        Self {
            model: UiModel::new(&bus),
            bus,
            tabs: Tabs::default(),
        }
    }
}

impl eframe::App for HoodRunnerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Poll bus → update view model
        self.model.pump();

        // Top bar (global status + kill switches)
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            widgets::controls::top_status_row(ui, &self.model.bot);

            ui.add_space(4.0);
            widgets::controls::kill_switch_row(ui, &self.bus, &self.model.bot);

            ui.add_space(4.0);
            self.tabs.ui(ui);
        });

        // Left watchlist
        egui::SidePanel::left("left_watchlist")
            .resizable(true)
            .min_width(220.0)
            .show(ctx, |ui| {
                ui.heading("Watchlist");
                ui.add_space(6.0);

                // updates UI state immediately (and still emits commands)
                widgets::controls::symbol_picker(ui, &self.bus, &mut self.model);
            });

        // Right “what the bot is doing”
        egui::SidePanel::right("right_status")
            .resizable(true)
            .min_width(260.0)
            .show(ctx, |ui| {
                ui.heading("What the bot is doing");
                ui.add_space(8.0);

                crate::tabs::positions::positions_panel(ui, &self.model);
                ui.separator();
                crate::tabs::orders::orders_panel(ui, &self.model);
            });

        // Center main pane (tab-dependent)
        egui::CentralPanel::default().show(ctx, |ui| match self.tabs.active {
            Tab::Overview => crate::tabs::overview::overview_panel(ui, &self.model),

            // NOTE: chart panel needs &mut UiModel (lazy replay candle loading + resample)
            Tab::Patterns => crate::tabs::chart::patterns_panel(ui, &mut self.model),

            Tab::Settings => crate::tabs::settings::settings_panel(ui, &self.bus, &mut self.model),
            Tab::Logs => crate::tabs::logs::logs_panel_main(ui, &mut self.model),
        });

        // Bottom logs (render AFTER CentralPanel so it always reserves space)
        egui::TopBottomPanel::bottom("bottom_logs")
            .resizable(true)
            .min_height(140.0)
            .show(ctx, |ui| {
                crate::tabs::logs::logs_panel(ui, &mut self.model);
            });

        // Smooth updates
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}