use glam::Vec2;
use rhino_core::{Color, Id, ObjectType, Project, Scene, Transform, Visual};
use rhino_logic::World;

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect,
    Ellipse,
    Image(String),
    Text { text: String, size: f32 },
}

#[derive(Clone, Debug)]
pub struct DrawItem {
    pub shape: Shape,
    pub center: Vec2,
    pub size: Vec2,
    pub angle: f32,
    pub depth: f32,
    pub color: Color,
    /// Чей это рисунок. Нужен редактору для выделения.
    pub entity: Option<Id>,
}

#[derive(Clone, Debug, Default)]
pub struct DrawList {
    pub clear: Option<Color>,
    pub items: Vec<DrawItem>,
}

impl DrawList {
    /// Самый верхний элемент под точкой мира. Поворот не учитываем,
    /// для выбора мышью этого достаточно.
    pub fn hit(&self, p: Vec2) -> Option<Id> {
        self.items.iter().rev().find_map(|it| {
            let half = it.size.abs() * 0.5;
            let d = p - it.center;
            (d.x.abs() <= half.x && d.y.abs() <= half.y)
                .then_some(it.entity)
                .flatten()
        })
    }
}

/// `image` нужен анимированным спрайтам: это путь к текущему кадру.
/// Если его нет, берётся обычная картинка спрайта.
fn item_for(t: &ObjectType, tr: &Transform, entity: Id, image: Option<&str>) -> DrawItem {
    let (shape, color) = match &t.visual {
        Visual::Rect { color } => (Shape::Rect, *color),
        Visual::Ellipse { color } => (Shape::Ellipse, *color),
        Visual::Sprite { path, tint } => (Shape::Image(image.unwrap_or(path.as_str()).to_string()), *tint),
        Visual::Text { text, size, color } => (
            Shape::Text {
                text: text.clone(),
                size: *size,
            },
            *color,
        ),
    };
    DrawItem {
        shape,
        center: tr.xy(),
        size: t.size * tr.scale_2d(),
        angle: tr.angle(),
        depth: tr.position.z,
        color,
        entity: Some(entity),
    }
}

/// Порядок слоёв сцены. Экземпляры с неизвестным слоем рисуются поверх всех.
fn layer_rank(scene: &Scene, layer: Id) -> Option<usize> {
    match scene.layers.iter().position(|l| l.id == layer) {
        Some(i) if scene.layers[i].visible => Some(i),
        Some(_) => None,
        None => Some(scene.layers.len()),
    }
}

pub fn scene_draw_list(project: &Project, scene: &Scene) -> DrawList {
    let mut ranked: Vec<(usize, DrawItem)> = scene
        .instances
        .iter()
        .filter_map(|inst| {
            let rank = layer_rank(scene, inst.layer)?;
            let t = project.object_type(inst.type_id)?;
            Some((rank, item_for(t, &inst.transform, inst.id, t.idle_image())))
        })
        .collect();
    // Сортировка устойчивая: внутри слоя сохраняется порядок добавления.
    ranked.sort_by_key(|(rank, _)| *rank);
    DrawList {
        clear: Some(scene.background),
        items: ranked.into_iter().map(|(_, it)| it).collect(),
    }
}

pub fn world_draw_list(world: &World, scene: &Scene) -> DrawList {
    let mut ranked: Vec<(usize, DrawItem)> = world
        .entities()
        .filter_map(|e| {
            let rank = layer_rank(scene, e.layer)?;
            let t = world.object_type(e.type_id)?;
            Some((rank, item_for(t, &e.transform, e.id, world.frame_image(e))))
        })
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    DrawList {
        clear: Some(scene.background),
        items: ranked.into_iter().map(|(_, it)| it).collect(),
    }
}
