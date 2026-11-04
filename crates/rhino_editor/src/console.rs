use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Good,
    Warn,
    Error,
    Game,
}

pub struct Console {
    pub lines: VecDeque<(Level, String)>,
    pub unread: usize,
}

impl Default for Console {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            unread: 0,
        }
    }
}

impl Console {
    pub fn push(&mut self, level: Level, text: impl Into<String>) {
        self.lines.push_back((level, text.into()));
        while self.lines.len() > 2000 {
            self.lines.pop_front();
        }
        self.unread += 1;
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.push(Level::Info, text);
    }

    pub fn good(&mut self, text: impl Into<String>) {
        self.push(Level::Good, text);
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        self.push(Level::Warn, text);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.push(Level::Error, text);
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.unread = 0;
        ui.horizontal(|ui| {
            if ui.small_button("Очистить").clicked() {
                self.lines.clear();
            }
        });
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for (level, text) in &self.lines {
                    let color = match level {
                        Level::Info => crate::theme::MUTED,
                        Level::Good => crate::theme::GOOD,
                        Level::Warn => crate::theme::WARN,
                        Level::Error => crate::theme::BAD,
                        Level::Game => crate::theme::TEXT,
                    };
                    ui.label(egui::RichText::new(text).monospace().color(color));
                }
            });
    }
}
