use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Patterns, // (kept name for compatibility; UI label is "Chart")
    Settings,
    Logs,
}

pub struct Tabs {
    pub active: Tab,
}

impl Default for Tabs {
    fn default() -> Self {
        let replay = std::env::var("HOODRUNNER_REPLAY")
            .ok()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

        Self {
            active: if replay { Tab::Patterns } else { Tab::Overview },
        }
    }
}

impl Tabs {
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.active, Tab::Overview, "Overview");
            ui.selectable_value(&mut self.active, Tab::Patterns, "Chart");
            ui.selectable_value(&mut self.active, Tab::Settings, "Settings");
            ui.selectable_value(&mut self.active, Tab::Logs, "Logs");
        });
    }
}

pub mod overview;
pub mod chart;
pub mod positions;
pub mod orders;
pub mod settings;
pub mod logs;