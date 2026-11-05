use glam::{Mat4, Vec2, Vec3};

/// Камера отвечает за одно: куда на экране попадает точка мира.
pub trait Camera {
    fn view_projection(&self, viewport: Vec2) -> Mat4;

    /// Точка мира в пикселях экрана, начало в левом верхнем углу.
    /// `None`, если точка за камерой.
    fn project(&self, p: Vec3, viewport: Vec2) -> Option<Vec2> {
        let clip = self.view_projection(viewport) * p.extend(1.0);
        if clip.w <= 0.0 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some(Vec2::new(
            (ndc.x * 0.5 + 0.5) * viewport.x,
            (0.5 - ndc.y * 0.5) * viewport.y,
        ))
    }
}

/// Обычная 2D-камера: центр и масштаб. Ось Y смотрит вниз, как в Construct.
#[derive(Clone, Copy, Debug)]
pub struct Camera2D {
    pub center: Vec2,
    pub zoom: f32,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            center: Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

impl Camera2D {
    pub fn world_to_screen(&self, p: Vec2, viewport: Vec2) -> Vec2 {
        (p - self.center) * self.zoom + viewport * 0.5
    }

    pub fn screen_to_world(&self, s: Vec2, viewport: Vec2) -> Vec2 {
        (s - viewport * 0.5) / self.zoom + self.center
    }

    /// Масштаб вокруг точки под курсором: она остаётся на месте.
    pub fn zoom_at(&mut self, screen: Vec2, viewport: Vec2, factor: f32) {
        let before = self.screen_to_world(screen, viewport);
        self.zoom = (self.zoom * factor).clamp(0.05, 20.0);
        let after = self.screen_to_world(screen, viewport);
        self.center += before - after;
    }

    /// Камера игры: показывает область `view` вокруг `center`, вписанную
    /// в окно целиком. Если пропорции окна другие, по краям остаются поля.
    pub fn letterbox(view: Vec2, center: Vec2, viewport: Vec2, padding: f32) -> Self {
        let mut cam = Self::default();
        cam.fit(view, viewport, padding);
        cam.center = center;
        cam
    }

    /// Вписать прямоугольник мира в окно с отступом.
    pub fn fit(&mut self, area: Vec2, viewport: Vec2, padding: f32) {
        let avail = (viewport - Vec2::splat(padding * 2.0)).max(Vec2::splat(1.0));
        self.zoom = (avail.x / area.x).min(avail.y / area.y).clamp(0.05, 20.0);
        self.center = area * 0.5;
    }
}

impl Camera for Camera2D {
    fn view_projection(&self, viewport: Vec2) -> Mat4 {
        let half = viewport * 0.5 / self.zoom;
        // bottom и top переставлены: так Y мира растёт вниз, как на экране.
        Mat4::orthographic_rh(
            self.center.x - half.x,
            self.center.x + half.x,
            self.center.y + half.y,
            self.center.y - half.y,
            -1000.0,
            1000.0,
        )
    }

    fn project(&self, p: Vec3, viewport: Vec2) -> Option<Vec2> {
        // Для 2D считаем напрямую: быстрее и без потери точности.
        Some(self.world_to_screen(p.truncate(), viewport))
    }
}

/// Заготовка для будущего 3D. Уже рабочая: перспективная проекция
/// с камерой, смотрящей на цель.
#[derive(Clone, Copy, Debug)]
pub struct Camera3D {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            eye: Vec3::new(0.0, -5.0, 5.0),
            target: Vec3::ZERO,
            up: Vec3::Z,
            fov_y: 60f32.to_radians(),
            near: 0.1,
            far: 1000.0,
        }
    }
}

impl Camera for Camera3D {
    fn view_projection(&self, viewport: Vec2) -> Mat4 {
        let aspect = (viewport.x / viewport.y.max(1.0)).max(0.01);
        Mat4::perspective_rh(self.fov_y, aspect, self.near, self.far)
            * Mat4::look_at_rh(self.eye, self.target, self.up)
    }
}
