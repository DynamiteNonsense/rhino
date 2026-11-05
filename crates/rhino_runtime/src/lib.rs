//! Запуск собранной игры. Проект пользователя подключает этот крейт
//! и в `main` вызывает `rhino_runtime::run` со списком своих скриптов.

use std::path::{Path, PathBuf};

use glam::Vec2;
use rhino_core::Project;
use rhino_egui::{EguiBackend, TextureCache};
use rhino_logic::{Game, ScriptRegistry};
use rhino_render::{world_draw_list, Camera2D, RenderBackend};

/// Всё, что обычно нужно в скрипте, одной строкой: `use rhino_runtime::prelude::*;`
pub mod prelude {
    pub use glam::{Vec2, Vec3};
    pub use rhino_core::{Id, Key, Transform, Value};
    pub use rhino_logic::{Entity, Input, Script, ScriptRegistry, World};
}

pub fn run(project_path: impl AsRef<Path>, registry: ScriptRegistry) -> Result<(), String> {
    let path = project_path.as_ref().to_path_buf();
    let project = Project::load(&path)?;
    let root = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let title = project.name.clone();
    let [w, h] = project.settings.window;
    let game = Game::new(project, None, registry)?;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([w as f32, h as f32])
            .with_title(&title),
        ..Default::default()
    };
    eframe::run_native(
        &title,
        options,
        Box::new(move |_cc| {
            Ok(Box::new(RuntimeApp {
                game,
                textures: TextureCache::new(root),
            }))
        }),
    )
    .map_err(|e| e.to_string())
}

struct RuntimeApp {
    game: Game,
    textures: TextureCache,
}

impl eframe::App for RuntimeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        rhino_egui::collect_keys(ctx, &mut self.game.world.input);
        let dt = ctx.input(|i| i.stable_dt);

        let Some(scene) = self.game.project().scene(self.game.scene_id()).cloned() else {
            return;
        };

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(egui::Color32::BLACK))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let vs = Vec2::new(rect.width(), rect.height());
                let world = &self.game.world;
                let camera = Camera2D::letterbox(world.view_size, world.camera, vs, 0.0);

                if let Some(p) = ctx.input(|i| i.pointer.hover_pos()) {
                    let local = Vec2::new(p.x - rect.min.x, p.y - rect.min.y);
                    self.game.world.input.mouse = camera.screen_to_world(local, vs);
                }
                if ctx.input(|i| i.pointer.primary_clicked()) {
                    self.game.world.input.clicked = true;
                }

                self.game.step(dt);
                for line in self.game.world.log.drain(..) {
                    println!("{line}");
                }

                // Камера могла сдвинуться за этот кадр, поэтому пересчитываем её
                // уже после шага игры. Мышь при этом считалась по прошлому кадру,
                // разница в один кадр на глаз незаметна.
                let world = &self.game.world;
                let camera = Camera2D::letterbox(world.view_size, world.camera, vs, 0.0);
                let half = world.view_size * 0.5;

                // Видимая часть сцены, вокруг неё чёрные полосы, если пропорции окна другие.
                let tl = camera.world_to_screen(world.camera - half, vs);
                let br = camera.world_to_screen(world.camera + half, vs);
                let view_rect = egui::Rect::from_min_max(
                    rect.min + egui::vec2(tl.x, tl.y),
                    rect.min + egui::vec2(br.x, br.y),
                );
                let painter = ui.painter_at(view_rect);
                painter.rect_filled(view_rect, 0.0, rhino_egui::color32(scene.background));

                let list = world_draw_list(&self.game.world, &scene);
                EguiBackend {
                    painter: &painter,
                    rect,
                    textures: &mut self.textures,
                }
                .render(&list, &camera);
            });

        ctx.request_repaint();
    }
}
