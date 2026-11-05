use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::events::{Action, Condition, Event, EventSheet};
use crate::id::Id;
use crate::math::{Transform, Vec2};
use crate::value::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color(pub [u8; 4]);

impl Color {
    pub const WHITE: Color = Color([255, 255, 255, 255]);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color([r, g, b, 255])
    }

    /// Разбирает запись вида `#3a7bff` или `3a7bff`.
    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 && s.len() != 8 {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
        let a = if s.len() == 8 { byte(6)? } else { 255 };
        Some(Color([byte(0)?, byte(2)?, byte(4)?, a]))
    }

    pub fn to_hex(self) -> String {
        let [r, g, b, _] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}

/// Как объект выглядит. Для 3D сюда позже добавится вариант с мешем,
/// остальной код от этого не пострадает.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Visual {
    Rect {
        color: Color,
    },
    Ellipse {
        color: Color,
    },
    Sprite {
        path: String,
        #[serde(default)]
        tint: Color,
    },
    Text {
        text: String,
        size: f32,
        color: Color,
    },
}

impl Visual {
    pub fn color(&self) -> Color {
        match self {
            Visual::Rect { color } | Visual::Ellipse { color } | Visual::Text { color, .. } => {
                *color
            }
            Visual::Sprite { tint, .. } => *tint,
        }
    }

    pub fn set_color(&mut self, c: Color) {
        match self {
            Visual::Rect { color } | Visual::Ellipse { color } | Visual::Text { color, .. } => {
                *color = c
            }
            Visual::Sprite { tint, .. } => *tint = c,
        }
    }

    pub fn kind_title(&self) -> &'static str {
        match self {
            Visual::Rect { .. } => "Прямоугольник",
            Visual::Ellipse { .. } => "Эллипс",
            Visual::Sprite { .. } => "Спрайт",
            Visual::Text { .. } => "Текст",
        }
    }
}

/// Готовые поведения в духе Construct. Здесь только настройки:
/// сама логика живёт в `rhino_logic`, чтобы ядро оставалось чистыми данными.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Behavior {
    /// Платформер: бег, прыжок, гравитация, стоит на твёрдых объектах.
    Platform {
        max_speed: f32,
        acceleration: f32,
        jump_strength: f32,
        gravity: f32,
    },
    /// Движение в восьми направлениях со стрелок или WASD.
    EightDirection { max_speed: f32 },
    /// Летит вперёд по направлению своего угла.
    Bullet { speed: f32 },
    /// Сквозь такие объекты не проходят платформер и восьминаправленное движение.
    Solid,
    /// Постоянно вращается, градусы в секунду.
    Rotate { speed: f32 },
    /// Не даёт объекту выйти за границы сцены.
    BoundToScene,
    /// Удаляет объект, когда он улетел далеко за сцену.
    DestroyOutside,
    /// Камера следует за объектом. `lag` в секундах: 0 значит жёстко,
    /// без задержки, а 0.2 даёт мягкое догоняющее движение.
    ScrollTo {
        #[serde(default)]
        lag: f32,
    },
}

impl Behavior {
    /// Все поведения с разумными настройками по умолчанию.
    pub fn catalog() -> Vec<Behavior> {
        vec![
            Behavior::Platform {
                max_speed: 330.0,
                acceleration: 1500.0,
                jump_strength: 650.0,
                gravity: 1500.0,
            },
            Behavior::EightDirection { max_speed: 260.0 },
            Behavior::Bullet { speed: 500.0 },
            Behavior::Solid,
            Behavior::Rotate { speed: 90.0 },
            Behavior::BoundToScene,
            Behavior::DestroyOutside,
            Behavior::ScrollTo { lag: 0.15 },
        ]
    }

    pub fn title(&self) -> &'static str {
        match self {
            Behavior::Platform { .. } => "Платформер",
            Behavior::EightDirection { .. } => "8 направлений",
            Behavior::Bullet { .. } => "Пуля",
            Behavior::Solid => "Твёрдый",
            Behavior::Rotate { .. } => "Вращение",
            Behavior::BoundToScene => "В пределах сцены",
            Behavior::DestroyOutside => "Удалять за сценой",
            Behavior::ScrollTo { .. } => "Камера следит",
        }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Behavior::Platform { .. } => "platform",
            Behavior::EightDirection { .. } => "eight_direction",
            Behavior::Bullet { .. } => "bullet",
            Behavior::Solid => "solid",
            Behavior::Rotate { .. } => "rotate",
            Behavior::BoundToScene => "bound_to_scene",
            Behavior::DestroyOutside => "destroy_outside",
            Behavior::ScrollTo { .. } => "scroll_to",
        }
    }

    pub fn from_key(key: &str) -> Option<Behavior> {
        Self::catalog().into_iter().find(|b| b.key() == key)
    }

    pub fn same_kind(&self, other: &Behavior) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// Покадровая анимация спрайта: набор картинок, которые сменяют друг друга.
/// Работает только у типов с видом «Спрайт». Первая анимация в списке
/// считается основной: с неё объект начинает игру, её первый кадр виден в редакторе.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Animation {
    pub name: String,
    /// Пути к картинкам относительно папки проекта, по порядку показа.
    #[serde(default)]
    pub frames: Vec<String>,
    /// Кадров в секунду.
    #[serde(default = "default_fps")]
    pub fps: f32,
    /// Повторять по кругу. Если нет, анимация останавливается на последнем кадре.
    #[serde(default = "yes")]
    pub looping: bool,
}

fn default_fps() -> f32 {
    8.0
}

impl Animation {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            frames: Vec::new(),
            fps: default_fps(),
            looping: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VariableDef {
    pub name: String,
    pub default: Value,
}

/// Тип объекта: «Игрок», «Монета», «Стена». На сцене живут его экземпляры.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectType {
    pub id: Id,
    pub name: String,
    pub visual: Visual,
    pub size: Vec2,
    #[serde(default)]
    pub behaviors: Vec<Behavior>,
    #[serde(default)]
    pub variables: Vec<VariableDef>,
    #[serde(default)]
    pub animations: Vec<Animation>,
}

impl ObjectType {
    pub fn has_behavior(&self, f: impl Fn(&Behavior) -> bool) -> bool {
        self.behaviors.iter().any(f)
    }

    pub fn variable(&self, name: &str) -> Option<&VariableDef> {
        self.variables.iter().find(|v| v.name == name)
    }

    /// Анимации учитываются только у спрайтов: прямоугольнику кадры ни к чему.
    pub fn animated(&self) -> bool {
        matches!(self.visual, Visual::Sprite { .. }) && !self.animations.is_empty()
    }

    pub fn animation(&self, name: &str) -> Option<&Animation> {
        // Регистр не важен: «Бег» и «бег» это одна анимация.
        let name = name.trim().to_lowercase();
        self.animations.iter().find(|a| a.name.to_lowercase() == name)
    }

    /// Какую картинку показывать, пока игра не запущена: первый кадр
    /// основной анимации, а если кадров нет, обычный файл спрайта.
    pub fn idle_image(&self) -> Option<&str> {
        let Visual::Sprite { path, .. } = &self.visual else {
            return None;
        };
        self.animations
            .first()
            .and_then(|a| a.frames.first())
            .map(String::as_str)
            .or(Some(path.as_str()))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: Id,
    pub name: String,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub id: Id,
    pub type_id: Id,
    pub layer: Id,
    pub transform: Transform,
    /// Только те переменные, которые отличаются от значений типа.
    #[serde(default)]
    pub variables: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: Id,
    pub name: String,
    pub size: Vec2,
    pub background: Color,
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub instances: Vec<Instance>,
    #[serde(default)]
    pub events: EventSheet,
    /// Rust-скрипты, которые запускаются вместе со сценой.
    #[serde(default)]
    pub scripts: Vec<String>,
}

impl Scene {
    pub fn instance(&self, id: Id) -> Option<&Instance> {
        self.instances.iter().find(|i| i.id == id)
    }

    pub fn instance_mut(&mut self, id: Id) -> Option<&mut Instance> {
        self.instances.iter_mut().find(|i| i.id == id)
    }

    pub fn first_layer(&self) -> Id {
        self.layers.first().map(|l| l.id).unwrap_or(Id::NONE)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub window: [u32; 2],
}

impl Default for Settings {
    fn default() -> Self {
        Self { window: [1280, 720] }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    #[serde(default = "format_version")]
    pub format: u32,
    pub next_id: u64,
    pub object_types: Vec<ObjectType>,
    pub scenes: Vec<Scene>,
    #[serde(default)]
    pub start_scene: Option<Id>,
    #[serde(default)]
    pub settings: Settings,
}

fn format_version() -> u32 {
    1
}

impl Project {
    /// Пустой проект с одной сценой и одним слоем.
    pub fn empty(name: &str) -> Self {
        let mut p = Project {
            name: name.to_string(),
            format: format_version(),
            next_id: 0,
            object_types: Vec::new(),
            scenes: Vec::new(),
            start_scene: None,
            settings: Settings::default(),
        };
        let scene = p.new_scene("Уровень 1");
        p.start_scene = Some(scene);
        p
    }

    /// Маленький платформер, чтобы после запуска было с чем играть.
    pub fn example() -> Self {
        let mut p = Project::empty("Первая игра");
        let scene_id = p.start_scene.unwrap();

        let player = p.add_type(
            "Игрок",
            Visual::Rect {
                color: Color::rgb(111, 155, 255),
            },
            Vec2::new(40.0, 56.0),
        );
        let ground = p.add_type(
            "Земля",
            Visual::Rect {
                color: Color::rgb(70, 76, 88),
            },
            Vec2::new(200.0, 40.0),
        );
        let coin = p.add_type(
            "Монета",
            Visual::Ellipse {
                color: Color::rgb(255, 205, 80),
            },
            Vec2::new(26.0, 26.0),
        );

        if let Some(t) = p.object_type_mut(player) {
            t.behaviors.push(Behavior::catalog()[0].clone());
            t.behaviors.push(Behavior::BoundToScene);
            t.variables.push(VariableDef {
                name: "очки".into(),
                default: Value::Number(0.0),
            });
        }
        if let Some(t) = p.object_type_mut(ground) {
            t.behaviors.push(Behavior::Solid);
        }

        let place = |p: &mut Project, ty: Id, x: f32, y: f32, sx: f32| {
            let id = p.fresh_id();
            let scene = p.scene_mut(scene_id).unwrap();
            let layer = scene.first_layer();
            let mut transform = Transform::from_xy(x, y);
            transform.scale.x = sx;
            scene.instances.push(Instance {
                id,
                type_id: ty,
                layer,
                transform,
                variables: BTreeMap::new(),
            });
        };
        place(&mut p, ground, 640.0, 700.0, 6.4);
        place(&mut p, ground, 330.0, 540.0, 1.0);
        place(&mut p, ground, 900.0, 430.0, 1.2);
        place(&mut p, player, 200.0, 600.0, 1.0);
        for (x, y) in [(330.0, 490.0), (870.0, 380.0), (930.0, 380.0), (600.0, 640.0)] {
            place(&mut p, coin, x, y, 1.0);
        }

        let e1 = p.fresh_id();
        let e2 = p.fresh_id();
        let scene = p.scene_mut(scene_id).unwrap();
        scene.events.events.push(Event {
            id: e1,
            enabled: true,
            comment: Some("Собираем монеты".into()),
            conditions: vec![Condition::Collides {
                object: player,
                other: coin,
            }],
            actions: vec![
                Action::Destroy { object: coin },
                Action::AddVar {
                    object: player,
                    var: "очки".into(),
                    amount: 1.0,
                },
            ],
            children: vec![],
        });
        scene.events.events.push(Event {
            id: e2,
            enabled: true,
            comment: None,
            conditions: vec![Condition::KeyPressed {
                key: crate::events::Key::Escape,
            }],
            actions: vec![Action::RestartScene],
            children: vec![],
        });
        p
    }

    pub fn fresh_id(&mut self) -> Id {
        self.next_id += 1;
        Id(self.next_id)
    }

    pub fn new_scene(&mut self, name: &str) -> Id {
        let id = self.fresh_id();
        let layer = self.fresh_id();
        self.scenes.push(Scene {
            id,
            name: name.to_string(),
            size: Vec2::new(1280.0, 720.0),
            background: Color::rgb(30, 33, 40),
            layers: vec![Layer {
                id: layer,
                name: "Основной".into(),
                visible: true,
                locked: false,
            }],
            instances: Vec::new(),
            events: EventSheet::default(),
            scripts: Vec::new(),
        });
        id
    }

    pub fn add_type(&mut self, name: &str, visual: Visual, size: Vec2) -> Id {
        let id = self.fresh_id();
        let name = self.unique_type_name(name);
        self.object_types.push(ObjectType {
            id,
            name,
            visual,
            size,
            behaviors: Vec::new(),
            variables: Vec::new(),
            animations: Vec::new(),
        });
        id
    }

    pub fn object_type(&self, id: Id) -> Option<&ObjectType> {
        self.object_types.iter().find(|t| t.id == id)
    }

    pub fn object_type_mut(&mut self, id: Id) -> Option<&mut ObjectType> {
        self.object_types.iter_mut().find(|t| t.id == id)
    }

    pub fn type_by_name(&self, name: &str) -> Option<&ObjectType> {
        let name = name.trim().to_lowercase();
        self.object_types
            .iter()
            .find(|t| t.name.to_lowercase() == name)
    }

    pub fn type_name(&self, id: Id) -> String {
        self.object_type(id)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| format!("<нет типа {id}>"))
    }

    pub fn scene(&self, id: Id) -> Option<&Scene> {
        self.scenes.iter().find(|s| s.id == id)
    }

    pub fn scene_mut(&mut self, id: Id) -> Option<&mut Scene> {
        self.scenes.iter_mut().find(|s| s.id == id)
    }

    pub fn scene_name(&self, id: Id) -> String {
        self.scene(id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| format!("<нет сцены {id}>"))
    }

    pub fn start_scene_id(&self) -> Option<Id> {
        self.start_scene
            .filter(|id| self.scene(*id).is_some())
            .or_else(|| self.scenes.first().map(|s| s.id))
    }

    /// «Монета», «Монета 2», «Монета 3»… чтобы имена не повторялись.
    pub fn unique_type_name(&self, base: &str) -> String {
        let base = base.trim();
        let base = if base.is_empty() { "Объект" } else { base };
        if self.type_by_name(base).is_none() {
            return base.to_string();
        }
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|name| self.type_by_name(name).is_none())
            .unwrap()
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Не удалось прочитать {}: {e}", path.display()))?;
        serde_json::from_str(&text)
            .map_err(|e| format!("Файл проекта {} повреждён: {e}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Пишем во временный файл и переименовываем, чтобы при сбое
        // не остаться с наполовину записанным проектом.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)
            .map_err(|e| format!("Не удалось записать {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path)
            .map_err(|e| format!("Не удалось сохранить {}: {e}", path.display()))
    }
}
