// В release-сборке на Windows не открываем чёрное окно консоли рядом с редактором.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Редактор Rhino.
//!
//! Устроен просто: всё состояние лежит в `EditorApp`, интерфейс каждый кадр
//! рисуется заново, а проект меняется только через правки (`Edit`).
//! Панели не трогают проект напрямую, они складывают правки в очередь,
//! и в конце кадра те применяются разом. Так отмена работает для всего,
//! включая изменения от ИИ.

mod ai_ui;
mod app;
mod code_ui;
mod console;
mod events_ui;
mod history;
mod inspector;
mod mcp_host;
mod objects;
mod palette;
mod scaffold;
mod settings;
mod theme;
mod viewport;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let project_path = std::env::args().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0])
            .with_title("Rhino"),
        ..Default::default()
    };
    eframe::run_native(
        "Rhino",
        options,
        Box::new(move |cc| Ok(Box::new(app::EditorApp::new(cc, project_path)))),
    )
}
