//! Описание кадра без привязки к графическому API.
//!
//! Сцена и мир превращаются в `DrawList`, плоский список того, что надо
//! нарисовать. Как именно рисовать, решает бэкенд. Сейчас он один и
//! работает через egui, позже рядом появится wgpu с полноценным 3D.
//! Камера тоже абстрактная: 2D и 3D отличаются только матрицей.

pub mod camera;
pub mod draw;

pub use camera::{Camera, Camera2D, Camera3D};
pub use draw::{scene_draw_list, world_draw_list, DrawItem, DrawList, Shape};

/// То, что должен уметь любой бэкенд отрисовки.
pub trait RenderBackend {
    fn render(&mut self, list: &DrawList, camera: &dyn Camera);
}
