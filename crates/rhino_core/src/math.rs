//! Математика. Позиции хранятся в трёх измерениях с самого начала:
//! 2D-игра просто живёт в плоскости z = 0, а z служит глубиной отрисовки.
//! Когда появится 3D, формат сцен менять не придётся.

pub use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    pub fn from_xy(x: f32, y: f32) -> Self {
        Self {
            position: Vec3::new(x, y, 0.0),
            ..Default::default()
        }
    }

    pub fn xy(&self) -> Vec2 {
        self.position.truncate()
    }

    pub fn set_xy(&mut self, p: Vec2) {
        self.position.x = p.x;
        self.position.y = p.y;
    }

    /// Поворот в плоскости экрана, в радианах.
    pub fn angle(&self) -> f32 {
        self.rotation.to_euler(EulerRot::ZYX).0
    }

    pub fn set_angle(&mut self, radians: f32) {
        self.rotation = Quat::from_rotation_z(radians);
    }

    pub fn scale_2d(&self) -> Vec2 {
        self.scale.truncate()
    }
}

/// Прямоугольник, выровненный по осям. Нужен для попадания мышью
/// и для простых столкновений.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb {
    pub fn from_center(center: Vec2, size: Vec2) -> Self {
        let half = size.abs() * 0.5;
        Self {
            min: center - half,
            max: center + half,
        }
    }

    pub fn intersects(&self, other: &Aabb) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
    }

    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }
}
