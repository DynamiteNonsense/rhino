//! Бэкенд отрисовки поверх egui. Его используют и редактор, и собранная игра.
//!
//! Для 2D-прототипов и небольших игр этого хватает с запасом. Когда понадобится
//! много объектов, шейдеры или 3D, рядом встанет бэкенд на wgpu с тем же
//! интерфейсом `RenderBackend`, и остальной код этого не заметит.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::{Color32, Pos2, Stroke};
use glam::{Vec2, Vec3};
use rhino_core::{Color, Key};
use rhino_logic::Input;
use rhino_render::{Camera, DrawList, RenderBackend, Shape};

pub fn color32(c: Color) -> Color32 {
    let [r, g, b, a] = c.0;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn from_color32(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color([r, g, b, a])
}

/// Кэш текстур спрайтов. Пути считаются от папки проекта.
pub struct TextureCache {
    root: PathBuf,
    map: HashMap<String, Option<egui::TextureHandle>>,
}

impl TextureCache {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            map: HashMap::new(),
        }
    }

    pub fn set_root(&mut self, root: PathBuf) {
        if root != self.root {
            self.root = root;
            self.map.clear();
        }
    }

    /// Забыть все текстуры, например после того как художник обновил файлы.
    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn get(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureId> {
        if !self.map.contains_key(path) {
            let loaded = image::open(self.root.join(path)).ok().map(|img| {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                ctx.load_texture(path, color, egui::TextureOptions::LINEAR)
            });
            self.map.insert(path.to_string(), loaded);
        }
        self.map.get(path).and_then(|h| h.as_ref().map(|h| h.id()))
    }
}

/// Рисует список в прямоугольник `rect` через painter egui.
pub struct EguiBackend<'a> {
    pub painter: &'a egui::Painter,
    pub rect: egui::Rect,
    pub textures: &'a mut TextureCache,
}

impl<'a> EguiBackend<'a> {
    fn to_screen(&self, cam: &dyn Camera, p: Vec2, depth: f32) -> Option<Pos2> {
        let vs = Vec2::new(self.rect.width(), self.rect.height());
        cam.project(Vec3::new(p.x, p.y, depth), vs)
            .map(|s| self.rect.min + egui::vec2(s.x, s.y))
    }
}

impl<'a> RenderBackend for EguiBackend<'a> {
    fn render(&mut self, list: &DrawList, camera: &dyn Camera) {
        let ctx = self.painter.ctx().clone();
        for item in &list.items {
            let (sin, cos) = item.angle.sin_cos();
            let local_to_world = |l: Vec2| -> Vec2 {
                let s = l * item.size;
                item.center + Vec2::new(s.x * cos - s.y * sin, s.x * sin + s.y * cos)
            };
            let color = color32(item.color);

            let quad: Option<Vec<Pos2>> = [
                Vec2::new(-0.5, -0.5),
                Vec2::new(0.5, -0.5),
                Vec2::new(0.5, 0.5),
                Vec2::new(-0.5, 0.5),
            ]
            .into_iter()
            .map(|c| self.to_screen(camera, local_to_world(c), item.depth))
            .collect();

            match &item.shape {
                Shape::Rect => {
                    if let Some(pts) = quad {
                        self.painter
                            .add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
                    }
                }
                Shape::Ellipse => {
                    let pts: Option<Vec<Pos2>> = (0..40)
                        .map(|i| {
                            let a = i as f32 / 40.0 * std::f32::consts::TAU;
                            let l = Vec2::new(a.cos() * 0.5, a.sin() * 0.5);
                            self.to_screen(camera, local_to_world(l), item.depth)
                        })
                        .collect();
                    if let Some(pts) = pts {
                        self.painter
                            .add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
                    }
                }
                Shape::Image(path) => {
                    let Some(pts) = quad else { continue };
                    match self.textures.get(&ctx, path) {
                        Some(tex) => {
                            let mut mesh = egui::Mesh::with_texture(tex);
                            let uvs = [
                                egui::pos2(0.0, 0.0),
                                egui::pos2(1.0, 0.0),
                                egui::pos2(1.0, 1.0),
                                egui::pos2(0.0, 1.0),
                            ];
                            for (pos, uv) in pts.iter().zip(uvs) {
                                mesh.vertices.push(egui::epaint::Vertex {
                                    pos: *pos,
                                    uv,
                                    color,
                                });
                            }
                            mesh.add_triangle(0, 1, 2);
                            mesh.add_triangle(0, 2, 3);
                            self.painter.add(egui::Shape::mesh(mesh));
                        }
                        None => {
                            // Картинки нет: рисуем заметную заглушку, а не пустоту.
                            self.painter.add(egui::Shape::convex_polygon(
                                pts.clone(),
                                Color32::from_rgba_unmultiplied(255, 90, 140, 40),
                                Stroke::new(1.5_f32, Color32::from_rgb(255, 90, 140)),
                            ));
                            self.painter.line_segment([pts[0], pts[2]], Stroke::new(1.0_f32, Color32::from_rgb(255, 90, 140)));
                        }
                    }
                }
                Shape::Text { text, size } => {
                    let (Some(c), Some(r)) = (
                        self.to_screen(camera, item.center, item.depth),
                        self.to_screen(camera, item.center + Vec2::X, item.depth),
                    ) else {
                        continue;
                    };
                    let scale = (r - c).length().max(0.01);
                    self.painter.text(
                        c,
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional((size * scale).clamp(4.0, 400.0)),
                        color,
                    );
                }
            }
        }
    }
}

pub fn map_key(key: egui::Key) -> Option<Key> {
    Some(match key {
        egui::Key::ArrowLeft => Key::Left,
        egui::Key::ArrowRight => Key::Right,
        egui::Key::ArrowUp => Key::Up,
        egui::Key::ArrowDown => Key::Down,
        egui::Key::Space => Key::Space,
        egui::Key::Enter => Key::Enter,
        egui::Key::Escape => Key::Escape,
        egui::Key::W => Key::W,
        egui::Key::A => Key::A,
        egui::Key::S => Key::S,
        egui::Key::D => Key::D,
        egui::Key::Z => Key::Z,
        egui::Key::X => Key::X,
        _ => return None,
    })
}

/// Переносит события клавиатуры egui во ввод игры.
pub fn collect_keys(ctx: &egui::Context, input: &mut Input) {
    ctx.input(|i| {
        for ev in &i.events {
            if let egui::Event::Key {
                key,
                pressed,
                repeat,
                ..
            } = ev
            {
                let Some(k) = map_key(*key) else { continue };
                if *pressed && !*repeat {
                    input.press(k);
                } else if !*pressed {
                    input.release(k);
                }
            }
        }
        // Окно потеряло фокус: отпускаем всё, иначе персонаж убежит сам.
        if !i.focused {
            input.down.clear();
        }
    });
}
