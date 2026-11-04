//! Левая панель: типы объектов. Отсюда их перетаскивают на сцену.

use egui::{RichText, Sense};
use rhino_core::{Color, Edit, Id, Vec2, Visual};
use rhino_egui::color32;

use crate::app::{EditorApp, Selection};
use crate::theme;

/// Груз при перетаскивании типа из панели во вьюпорт.
#[derive(Clone, Copy, Debug)]
pub struct DragObject(pub Id);

/// Заготовки для кнопки «+». Цвета подобраны так, чтобы новые объекты
/// сразу различались на сцене.
pub fn presets() -> Vec<(&'static str, Visual, Vec2)> {
    vec![
        ("Прямоугольник", Visual::Rect { color: Color::rgb(120, 150, 210) }, Vec2::new(64.0, 64.0)),
        ("Круг", Visual::Ellipse { color: Color::rgb(240, 170, 90) }, Vec2::new(48.0, 48.0)),
        ("Спрайт", Visual::Sprite { path: "assets/sprite.png".into(), tint: Color::WHITE }, Vec2::new(64.0, 64.0)),
        ("Текст", Visual::Text { text: "Текст".into(), size: 28.0, color: Color::rgb(235, 235, 240) }, Vec2::new(160.0, 40.0)),
    ]
}

pub fn create_from_preset(app: &mut EditorApp, index: usize) {
    let Some((name, visual, size)) = presets().into_iter().nth(index) else { return };
    match app.apply_now(Edit::CreateObjectType { name: name.into(), visual: Some(visual), size: Some(size) }, None) {
        Ok(Some(id)) => app.selection = Selection::ObjectType(id),
        Ok(None) => {}
        Err(e) => app.console.warn(e),
    }
}

pub fn show(app: &mut EditorApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Объекты").heading());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button(RichText::new("+").size(18.0), |ui| {
                ui.set_min_width(180.0);
                for (i, (name, _, _)) in presets().iter().enumerate() {
                    if ui.button(*name).clicked() {
                        create_from_preset(app, i);
                        ui.close_menu();
                    }
                }
            });
        });
    });
    ui.add_space(6.0);

    if app.project.object_types.is_empty() {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.label(theme::muted("Пока пусто."));
            ui.label(theme::muted("Нажмите «+», чтобы создать объект,"));
            ui.label(theme::muted("и перетащите его на сцену."));
        });
        return;
    }

    let types: Vec<(Id, String, Visual, usize)> = app
        .project
        .object_types
        .iter()
        .map(|t| {
            let count = app
                .project
                .scene(app.scene)
                .map(|s| s.instances.iter().filter(|i| i.type_id == t.id).count())
                .unwrap_or(0);
            (t.id, t.name.clone(), t.visual.clone(), count)
        })
        .collect();

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (id, name, visual, count) in types {
            let selected = app.selection == Selection::ObjectType(id);
            let drag_id = egui::Id::new(("drag-object", id));
            let drag = ui.dnd_drag_source(drag_id, DragObject(id), |ui| {
                object_row(ui, drag_id.with("click"), &name, &visual, count, selected)
            });
            let resp = drag.inner | drag.response;
            if resp.clicked() {
                app.selection = Selection::ObjectType(id);
            }
            resp.on_hover_text("Перетащите на сцену. Клик открывает настройки типа.")
                .context_menu(|ui| {
                    if ui.button("Удалить тип и все его экземпляры").clicked() {
                        app.queue(Edit::DeleteObjectType { id });
                        ui.close_menu();
                    }
                });
        }
    });
}

/// Строка типа в списке. Возвращает отклик на клик по всей строке.
fn object_row(
    ui: &mut egui::Ui,
    click_id: egui::Id,
    name: &str,
    visual: &Visual,
    count: usize,
    selected: bool,
) -> egui::Response {
    let fill = if selected { theme::SURFACE_HI } else { theme::SURFACE };
    let frame = egui::Frame::none()
        .fill(fill)
        .rounding(10.0)
        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::hover());
                let c = color32(visual.color());
                match visual {
                    Visual::Ellipse { .. } => {
                        ui.painter().circle_filled(r.center(), 10.0, c);
                    }
                    Visual::Text { .. } => {
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "T", egui::FontId::proportional(16.0), c);
                    }
                    Visual::Sprite { .. } => {
                        ui.painter().rect_stroke(r.shrink(2.0), 4.0, egui::Stroke::new(1.5_f32, theme::ACCENT));
                    }
                    Visual::Rect { .. } => {
                        ui.painter().rect_filled(r.shrink(2.0), 5.0, c);
                    }
                }
                ui.label(name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if count > 0 {
                        ui.label(theme::muted(count.to_string()).size(12.0));
                    }
                });
            });
        });
    let click = ui.interact(frame.response.rect, click_id, Sense::click());
    ui.add_space(2.0);
    click
}
