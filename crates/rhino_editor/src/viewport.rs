//! Сцена в центре экрана. Здесь собрана вся работа мышью:
//! панорама средней или правой кнопкой (или с зажатым пробелом),
//! масштаб колесом к курсору, выбор, перетаскивание, растяжение за углы
//! и приём объектов, которые перетащили из панели слева.

use egui::{Color32, Key, PointerButton, Pos2, Rect, RichText, Sense, Stroke};
use glam::Vec2;
use rhino_core::{Edit, Id};
use rhino_egui::{color32, EguiBackend};
use rhino_render::{scene_draw_list, world_draw_list, Camera2D, DrawItem, RenderBackend};

use crate::app::{EditorApp, Selection};
use crate::console::Level;
use crate::objects::DragObject;
use crate::theme;

const HANDLE: f32 = 7.0;

pub struct ViewportState {
    pub camera: Camera2D,
    pub grid: f32,
    pub snap: bool,
    pub show_grid: bool,
    fit_pending: bool,
    drag: Option<DragMode>,
    menu_target: Option<Id>,
}

#[derive(Clone, Copy)]
enum DragMode {
    Move { instance: Id, offset: Vec2 },
    /// Растяжение за угол: противоположный угол стоит на месте.
    Scale { instance: Id, anchor: Vec2, base: Vec2, sign: Vec2 },
    Pan,
}

impl ViewportState {
    pub fn new(grid: f32, snap: bool) -> Self {
        Self {
            camera: Camera2D::default(),
            grid,
            snap,
            show_grid: true,
            fit_pending: true,
            drag: None,
            menu_target: None,
        }
    }

    pub fn request_fit(&mut self) {
        self.fit_pending = true;
    }

    fn snap_point(&self, p: Vec2, alt: bool) -> Vec2 {
        // Alt временно отключает привязку, как в большинстве редакторов.
        if self.snap && !alt && self.grid > 0.0 {
            (p / self.grid).round() * self.grid
        } else {
            p
        }
    }
}

fn local(p: Pos2, rect: Rect) -> Vec2 {
    Vec2::new(p.x - rect.min.x, p.y - rect.min.y)
}

fn screen(v: Vec2, rect: Rect) -> Pos2 {
    rect.min + egui::vec2(v.x, v.y)
}

/// Углы элемента на экране с учётом поворота.
fn corners(item: &DrawItem, cam: &Camera2D, rect: Rect, vs: Vec2) -> [Pos2; 4] {
    let (s, c) = item.angle.sin_cos();
    let h = item.size * 0.5;
    [
        Vec2::new(-h.x, -h.y),
        Vec2::new(h.x, -h.y),
        Vec2::new(h.x, h.y),
        Vec2::new(-h.x, h.y),
    ]
    .map(|l| {
        let w = item.center + Vec2::new(l.x * c - l.y * s, l.x * s + l.y * c);
        screen(cam.world_to_screen(w, vs), rect)
    })
}

pub fn show(app: &mut EditorApp, ui: &mut egui::Ui) {
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let vs = Vec2::new(rect.width(), rect.height());

    if app.play.is_some() {
        play_view(app, ui, rect, &response, &painter, vs);
    } else {
        edit_view(app, ui, rect, &response, &painter, vs);
    }
}

fn play_view(
    app: &mut EditorApp,
    ui: &mut egui::Ui,
    rect: Rect,
    response: &egui::Response,
    painter: &egui::Painter,
    vs: Vec2,
) {
    let ctx = ui.ctx().clone();
    let Some(play) = app.play.as_mut() else { return };
    let Some(scene) = play.game.project().scene(play.game.scene_id()).cloned() else {
        return;
    };

    play.camera = Camera2D::letterbox(play.game.world.view_size, play.game.world.camera, vs, 24.0);
    rhino_egui::collect_keys(&ctx, &mut play.game.world.input);
    if let Some(p) = response.hover_pos() {
        play.game.world.input.mouse = play.camera.screen_to_world(local(p, rect), vs);
    }
    if response.clicked() {
        play.game.world.input.clicked = true;
    }
    if !play.paused {
        let dt = ctx.input(|i| i.stable_dt);
        play.game.step(dt);
    }

    // После шага камера могла уехать, поэтому берём её свежую.
    play.camera = Camera2D::letterbox(play.game.world.view_size, play.game.world.camera, vs, 24.0);
    let half = play.game.world.view_size * 0.5;
    let tl = screen(play.camera.world_to_screen(play.game.world.camera - half, vs), rect);
    let br = screen(play.camera.world_to_screen(play.game.world.camera + half, vs), rect);
    let view_rect = Rect::from_min_max(tl, br);
    painter.rect_filled(view_rect, 6.0, color32(scene.background));
    let clipped = painter.with_clip_rect(view_rect.intersect(rect));
    let list = world_draw_list(&play.game.world, &scene);
    EguiBackend {
        painter: &clipped,
        rect,
        textures: &mut app.textures,
    }
    .render(&list, &play.camera);

    let logs: Vec<String> = play.game.world.log.drain(..).collect();
    let paused = play.paused;
    let entities = play.game.world.entities().count();

    let bar = Rect::from_min_size(rect.left_top() + egui::vec2(12.0, 12.0), egui::vec2(120.0, 28.0));
    let label = if paused { "▶  Продолжить" } else { "❚❚  Пауза" };
    if ui.put(bar, egui::Button::new(label)).clicked() {
        if let Some(p) = app.play.as_mut() {
            p.paused = !p.paused;
        }
    }
    painter.text(
        rect.left_bottom() + egui::vec2(14.0, -12.0),
        egui::Align2::LEFT_BOTTOM,
        format!("Объектов: {entities}   F5 остановить"),
        egui::FontId::proportional(12.0),
        theme::MUTED,
    );

    for line in logs {
        app.console.push(Level::Game, line);
    }
    ctx.request_repaint();
}

fn edit_view(
    app: &mut EditorApp,
    ui: &mut egui::Ui,
    rect: Rect,
    response: &egui::Response,
    painter: &egui::Painter,
    vs: Vec2,
) {
    let Some(scene) = app.project.scene(app.scene).cloned() else {
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Сцена не выбрана", egui::FontId::proportional(16.0), theme::MUTED);
        return;
    };
    if app.viewport.fit_pending {
        app.viewport.camera.fit(scene.size, vs, 56.0);
        app.viewport.fit_pending = false;
    }

    let (space, alt, scroll, zoom_delta, press_origin) = ui.input(|i| {
        (
            i.key_down(Key::Space),
            i.modifiers.alt,
            i.smooth_scroll_delta.y,
            i.zoom_delta(),
            i.pointer.press_origin(),
        )
    });

    // Масштаб колесом или щипком, точка под курсором остаётся на месте.
    if response.hovered() {
        let factor = zoom_delta * (scroll * 0.0015).exp();
        if (factor - 1.0).abs() > 1e-4 {
            if let Some(p) = response.hover_pos() {
                app.viewport.camera.zoom_at(local(p, rect), vs, factor);
            }
        }
    }

    let cam = app.viewport.camera;
    let list = scene_draw_list(&app.project, &scene);
    let to_world = |p: Pos2| cam.screen_to_world(local(p, rect), vs);
    let mouse = response.hover_pos().map(to_world);
    let selected = match app.selection {
        Selection::Instance(id) => Some(id),
        _ => None,
    };
    let selected_item = selected.and_then(|id| list.items.iter().find(|it| it.entity == Some(id)));

    // ---------- Начало перетаскивания ----------
    if response.drag_started() {
        let origin = press_origin.unwrap_or(rect.center());
        let w = to_world(origin);
        let by_primary = response.dragged_by(PointerButton::Primary);
        let handle = selected_item.and_then(|it| handle_hit(it, &cam, rect, vs, origin));
        let mode = if !by_primary || space {
            Some(DragMode::Pan)
        } else if let Some((instance, anchor)) = handle {
            // Масштаб считаем от исходного размера типа, знак сохраняем,
            // чтобы отражённый объект не перевернулся обратно.
            let inst = scene.instance(instance);
            let base = inst
                .and_then(|i| app.project.object_type(i.type_id))
                .map(|t| t.size)
                .unwrap_or(Vec2::ONE);
            let s = inst.map(|i| i.transform.scale_2d()).unwrap_or(Vec2::ONE);
            let sign = Vec2::new(if s.x < 0.0 { -1.0 } else { 1.0 }, if s.y < 0.0 { -1.0 } else { 1.0 });
            Some(DragMode::Scale { instance, anchor, base, sign })
        } else if let Some(id) = list.hit(w) {
            app.selection = Selection::Instance(id);
            let pos = scene.instance(id).map(|i| i.transform.xy()).unwrap_or(w);
            Some(DragMode::Move { instance: id, offset: pos - w })
        } else {
            Some(DragMode::Pan)
        };
        app.viewport.drag = mode;
    }

    // ---------- Само перетаскивание ----------
    if response.dragged() {
        match app.viewport.drag {
            Some(DragMode::Pan) => {
                let d = response.drag_delta();
                app.viewport.camera.center -= Vec2::new(d.x, d.y) / cam.zoom;
            }
            Some(DragMode::Move { instance, offset }) => {
                if let Some(m) = response.interact_pointer_pos().map(to_world) {
                    let p = app.viewport.snap_point(m + offset, alt);
                    app.queue_merge(
                        Edit::SetTransform { scene: scene.id, instance, x: Some(p.x), y: Some(p.y), angle: None, scale_x: None, scale_y: None },
                        format!("move:{instance}"),
                    );
                }
            }
            Some(DragMode::Scale { instance, anchor, base, sign }) => {
                if let Some(m) = response.interact_pointer_pos().map(to_world) {
                    let m = app.viewport.snap_point(m, alt);
                    let size = (m - anchor).abs().max(Vec2::splat(2.0));
                    let center = (m + anchor) * 0.5;
                    let scale = size / base.max(Vec2::splat(1.0)) * sign;
                    app.queue_merge(
                        Edit::SetTransform {
                            scene: scene.id,
                            instance,
                            x: Some(center.x),
                            y: Some(center.y),
                            angle: None,
                            scale_x: Some(scale.x),
                            scale_y: Some(scale.y),
                        },
                        format!("scale:{instance}"),
                    );
                }
            }
            None => {}
        }
    }
    if response.drag_stopped() {
        app.viewport.drag = None;
        app.history.seal();
    }

    // ---------- Клики ----------
    if response.clicked() {
        app.selection = match mouse.and_then(|m| list.hit(m)) {
            Some(id) => Selection::Instance(id),
            None => Selection::None,
        };
    }
    if response.double_clicked() {
        // Двойной клик по объекту открывает его тип: поведения, переменные, вид.
        if let Some(id) = mouse.and_then(|m| list.hit(m)) {
            if let Some(inst) = scene.instance(id) {
                app.selection = Selection::ObjectType(inst.type_id);
            }
        }
    }
    if response.secondary_clicked() {
        app.viewport.menu_target = mouse.and_then(|m| list.hit(m));
        if let Some(id) = app.viewport.menu_target {
            app.selection = Selection::Instance(id);
        }
    }
    response.context_menu(|ui| {
        let Some(id) = app.viewport.menu_target else {
            if ui.button("Вписать сцену в окно").clicked() {
                app.viewport.request_fit();
                ui.close_menu();
            }
            return;
        };
        if ui.button("Дублировать        Ctrl D").clicked() {
            if let Ok(Some(new_id)) = app.apply_now(Edit::DuplicateInstance { scene: scene.id, instance: id }, None) {
                app.selection = Selection::Instance(new_id);
            }
            ui.close_menu();
        }
        if ui.button("Открыть тип").clicked() {
            if let Some(inst) = scene.instance(id) {
                app.selection = Selection::ObjectType(inst.type_id);
            }
            ui.close_menu();
        }
        if ui.button("Удалить               Del").clicked() {
            app.queue(Edit::DeleteInstance { scene: scene.id, instance: id });
            ui.close_menu();
        }
    });

    // ---------- Отрисовка ----------
    let tl = screen(cam.world_to_screen(Vec2::ZERO, vs), rect);
    let br = screen(cam.world_to_screen(scene.size, vs), rect);
    let scene_rect = Rect::from_min_max(tl, br);
    painter.rect_filled(scene_rect, 4.0, color32(scene.background));
    if app.viewport.show_grid {
        draw_grid(painter, rect, scene_rect, app.viewport.grid * cam.zoom);
    }
    painter.rect_stroke(scene_rect, 4.0, Stroke::new(1.0_f32, theme::LINE));

    // Если сцена больше окна игры, показываем рамку того, что игрок увидит
    // на старте. Так сразу понятно, где кончается экран и начинается уровень.
    let window = app.project.settings.window;
    let view = Vec2::new(window[0] as f32, window[1] as f32);
    if scene.size.x > view.x + 0.5 || scene.size.y > view.y + 0.5 {
        let vb = screen(cam.world_to_screen(view.min(scene.size), vs), rect);
        let view_rect = Rect::from_min_max(tl, vb);
        painter.rect_stroke(view_rect, 0.0, Stroke::new(1.0_f32, theme::ACCENT.linear_multiply(0.45)));
        painter.text(
            view_rect.left_top() + egui::vec2(6.0, 4.0),
            egui::Align2::LEFT_TOP,
            "окно игры",
            egui::FontId::proportional(11.0),
            theme::ACCENT.linear_multiply(0.7),
        );
    }

    EguiBackend {
        painter,
        rect,
        textures: &mut app.textures,
    }
    .render(&list, &cam);

    // Лёгкая подсветка под курсором и чёткая рамка у выделенного.
    let hovered = mouse.and_then(|m| list.hit(m));
    if let Some(item) = hovered
        .filter(|h| Some(*h) != selected)
        .and_then(|h| list.items.iter().find(|it| it.entity == Some(h)))
    {
        painter.add(egui::Shape::closed_line(
            corners(item, &cam, rect, vs).to_vec(),
            Stroke::new(1.0_f32, Color32::from_white_alpha(70)),
        ));
    }
    if let Some(item) = list.items.iter().find(|it| selected.is_some() && it.entity == selected) {
        let pts = corners(item, &cam, rect, vs);
        painter.add(egui::Shape::closed_line(pts.to_vec(), Stroke::new(1.5_f32, theme::ACCENT)));
        if item.angle.abs() < 1e-3 {
            for p in pts {
                painter.rect(
                    Rect::from_center_size(p, egui::vec2(HANDLE, HANDLE)),
                    2.0,
                    theme::BG,
                    Stroke::new(1.5_f32, theme::ACCENT),
                );
            }
        }
    }

    // ---------- Перетаскивание из панели объектов ----------
    if let Some(payload) = response.dnd_hover_payload::<DragObject>() {
        if let (Some(m), Some(t)) = (mouse, app.project.object_type(payload.0)) {
            let p = app.viewport.snap_point(m, alt);
            let c = screen(cam.world_to_screen(p, vs), rect);
            let size = egui::vec2(t.size.x, t.size.y) * cam.zoom;
            painter.rect(
                Rect::from_center_size(c, size),
                3.0,
                theme::ACCENT.linear_multiply(0.15),
                Stroke::new(1.0_f32, theme::ACCENT),
            );
        }
    }
    if let Some(payload) = response.dnd_release_payload::<DragObject>() {
        if let Some(m) = mouse {
            let p = app.viewport.snap_point(m, alt);
            match app.apply_now(
                Edit::PlaceInstance { scene: scene.id, object: payload.0, x: p.x, y: p.y, layer: None },
                None,
            ) {
                Ok(Some(id)) => app.selection = Selection::Instance(id),
                Ok(None) => {}
                Err(e) => app.console.warn(e),
            }
        }
    }

    // ---------- Подсказки и мелкие кнопки ----------
    if scene.instances.is_empty() {
        painter.text(
            scene_rect.center(),
            egui::Align2::CENTER_CENTER,
            "Перетащите объект слева на сцену",
            egui::FontId::proportional(16.0),
            theme::MUTED,
        );
    }

    let status = match mouse {
        Some(m) => format!("{:.0}%   {:.0}, {:.0}", cam.zoom * 100.0, m.x, m.y),
        None => format!("{:.0}%", cam.zoom * 100.0),
    };
    painter.text(
        rect.left_bottom() + egui::vec2(14.0, -12.0),
        egui::Align2::LEFT_BOTTOM,
        status,
        egui::FontId::proportional(12.0),
        theme::MUTED,
    );

    let mut x = rect.right() - 12.0;
    let mut tool = |ui: &mut egui::Ui, text: &str, on: bool, tip: &str| -> bool {
        let w = 34.0;
        x -= w;
        let r = Rect::from_min_size(egui::pos2(x, rect.top() + 12.0), egui::vec2(w, 28.0));
        x -= 6.0;
        let color = if on { theme::ACCENT } else { theme::MUTED };
        ui.put(r, egui::Button::new(RichText::new(text).color(color)))
            .on_hover_text(tip)
            .clicked()
    };
    if tool(ui, "⤢", false, "Вписать сцену в окно") {
        app.viewport.request_fit();
    }
    if tool(ui, "⌗", app.viewport.snap, "Привязка к сетке (Alt временно отключает)") {
        app.viewport.snap = !app.viewport.snap;
        app.settings.snap = app.viewport.snap;
    }
    if tool(ui, "#", app.viewport.show_grid, "Показывать сетку") {
        app.viewport.show_grid = !app.viewport.show_grid;
    }
}

/// Попал ли курсор в угловую ручку. Возвращает экземпляр и противоположный угол.
fn handle_hit(item: &DrawItem, cam: &Camera2D, rect: Rect, vs: Vec2, p: Pos2) -> Option<(Id, Vec2)> {
    if item.angle.abs() >= 1e-3 {
        return None;
    }
    let id = item.entity?;
    let pts = corners(item, cam, rect, vs);
    let i = pts.iter().position(|c| (*c - p).length() <= HANDLE + 3.0)?;
    let opposite = pts[(i + 2) % 4];
    Some((id, cam.screen_to_world(local(opposite, rect), vs)))
}

fn draw_grid(painter: &egui::Painter, view: Rect, scene: Rect, step: f32) {
    if step < 6.0 {
        return;
    }
    let area = view.intersect(scene);
    if area.width() <= 0.0 || area.height() <= 0.0 {
        return;
    }
    let color = Color32::from_white_alpha(9);
    let stroke = Stroke::new(1.0_f32, color);
    let start_x = scene.min.x + ((area.min.x - scene.min.x) / step).ceil() * step;
    let mut x = start_x;
    while x <= area.max.x {
        painter.line_segment([egui::pos2(x, area.min.y), egui::pos2(x, area.max.y)], stroke);
        x += step;
    }
    let start_y = scene.min.y + ((area.min.y - scene.min.y) / step).ceil() * step;
    let mut y = start_y;
    while y <= area.max.y {
        painter.line_segment([egui::pos2(area.min.x, y), egui::pos2(area.max.x, y)], stroke);
        y += step;
    }
}
