use std::collections::{BTreeMap, HashMap, HashSet};

use rhino_core::{Aabb, Behavior, Id, Key, ObjectType, Project, Scene, Transform, Value, Vec2};

/// Экземпляр во время игры. В редакторе ему соответствует `Instance`,
/// но здесь есть ещё скорость и прочее состояние, которое не сохраняется.
#[derive(Clone, Debug)]
pub struct Entity {
    pub id: Id,
    pub type_id: Id,
    pub layer: Id,
    pub transform: Transform,
    pub vars: BTreeMap<String, Value>,
    pub velocity: Vec2,
    pub on_floor: bool,
    pub alive: bool,
}

/// Состояние ввода на текущий кадр. Его заполняет тот, кто владеет окном:
/// редактор в режиме игры или собранная игра.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub down: HashSet<Key>,
    pub pressed: HashSet<Key>,
    /// Позиция мыши в координатах сцены.
    pub mouse: Vec2,
    pub clicked: bool,
}

impl Input {
    pub fn press(&mut self, key: Key) {
        if self.down.insert(key) {
            self.pressed.insert(key);
        }
    }

    pub fn release(&mut self, key: Key) {
        self.down.remove(&key);
    }

    pub fn is_down(&self, key: Key) -> bool {
        self.down.contains(&key)
    }

    pub fn just_pressed(&self, key: Key) -> bool {
        self.pressed.contains(&key)
    }

    pub fn any_down(&self, keys: &[Key]) -> bool {
        keys.iter().any(|k| self.is_down(*k))
    }

    pub fn any_pressed(&self, keys: &[Key]) -> bool {
        keys.iter().any(|k| self.just_pressed(*k))
    }

    /// Вызывается в конце кадра: «нажата» живёт ровно один кадр.
    pub fn end_frame(&mut self) {
        self.pressed.clear();
        self.clicked = false;
    }
}

/// Просьбы к игре, которые нельзя выполнить посреди обхода событий.
#[derive(Clone, Debug)]
pub enum Request {
    Restart,
    GoTo(Id),
    RunScript { script: String, function: String },
}

pub struct World {
    entities: Vec<Entity>,
    types: HashMap<Id, ObjectType>,
    next_id: u64,
    default_layer: Id,
    pub time: f64,
    pub frame: u64,
    pub scene_size: Vec2,
    pub input: Input,
    pub log: Vec<String>,
    requests: Vec<Request>,
}

impl World {
    pub fn from_scene(project: &Project, scene: &Scene) -> World {
        let types: HashMap<Id, ObjectType> = project
            .object_types
            .iter()
            .map(|t| (t.id, t.clone()))
            .collect();

        let entities = scene
            .instances
            .iter()
            .filter_map(|inst| {
                let ty = types.get(&inst.type_id)?;
                let mut vars: BTreeMap<String, Value> = ty
                    .variables
                    .iter()
                    .map(|v| (v.name.clone(), v.default.clone()))
                    .collect();
                for (k, v) in &inst.variables {
                    vars.insert(k.clone(), v.clone());
                }
                Some(Entity {
                    id: inst.id,
                    type_id: inst.type_id,
                    layer: inst.layer,
                    transform: inst.transform,
                    vars,
                    velocity: Vec2::ZERO,
                    on_floor: false,
                    alive: true,
                })
            })
            .collect();

        World {
            entities,
            types,
            // Номера новых экземпляров не должны пересекаться с номерами из проекта.
            next_id: project.next_id + 1_000_000,
            default_layer: scene.first_layer(),
            time: 0.0,
            frame: 0,
            scene_size: scene.size,
            input: Input::default(),
            log: Vec::new(),
            requests: Vec::new(),
        }
    }

    // ---------- Чтение ----------

    /// Все живые экземпляры в порядке отрисовки.
    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.entities.iter().filter(|e| e.alive)
    }

    pub fn get(&self, id: Id) -> Option<&Entity> {
        self.entities.iter().find(|e| e.id == id && e.alive)
    }

    pub fn get_mut(&mut self, id: Id) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.id == id && e.alive)
    }

    pub fn ids_of(&self, type_id: Id) -> Vec<Id> {
        self.entities()
            .filter(|e| e.type_id == type_id)
            .map(|e| e.id)
            .collect()
    }

    /// Номер типа по имени, без учёта регистра. Удобно в скриптах:
    /// `world.type_id("Монета")`.
    pub fn type_id(&self, name: &str) -> Option<Id> {
        let name = name.to_lowercase();
        self.types
            .values()
            .find(|t| t.name.to_lowercase() == name)
            .map(|t| t.id)
    }

    pub fn object_type(&self, id: Id) -> Option<&ObjectType> {
        self.types.get(&id)
    }

    pub fn has_behavior(&self, type_id: Id, f: impl Fn(&Behavior) -> bool) -> bool {
        self.types
            .get(&type_id)
            .map(|t| t.has_behavior(f))
            .unwrap_or(false)
    }

    pub fn size_of(&self, e: &Entity) -> Vec2 {
        let base = self
            .types
            .get(&e.type_id)
            .map(|t| t.size)
            .unwrap_or(Vec2::splat(32.0));
        (base * e.transform.scale_2d()).abs()
    }

    pub fn entity_aabb(&self, e: &Entity) -> Aabb {
        Aabb::from_center(e.transform.xy(), self.size_of(e))
    }

    pub fn aabb(&self, id: Id) -> Option<Aabb> {
        self.get(id).map(|e| self.entity_aabb(e))
    }

    pub fn overlaps(&self, a: Id, b: Id) -> bool {
        match (self.aabb(a), self.aabb(b)) {
            (Some(x), Some(y)) => x.intersects(&y),
            _ => false,
        }
    }

    /// Самый верхний экземпляр под точкой.
    pub fn pick_at(&self, p: Vec2) -> Option<Id> {
        self.entities()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .find(|e| self.entity_aabb(e).contains(p))
            .map(|e| e.id)
    }

    /// Значение переменной: своё, иначе из типа, иначе ноль.
    pub fn var(&self, id: Id, name: &str) -> Value {
        let Some(e) = self.get(id) else {
            return Value::default();
        };
        if let Some(v) = e.vars.get(name) {
            return v.clone();
        }
        self.types
            .get(&e.type_id)
            .and_then(|t| t.variable(name))
            .map(|v| v.default.clone())
            .unwrap_or_default()
    }

    // ---------- Изменение ----------

    pub fn set_var(&mut self, id: Id, name: &str, value: Value) {
        if let Some(e) = self.get_mut(id) {
            e.vars.insert(name.to_string(), value);
        }
    }

    pub fn spawn(&mut self, type_id: Id, pos: Vec2) -> Option<Id> {
        let ty = self.types.get(&type_id)?;
        let vars = ty
            .variables
            .iter()
            .map(|v| (v.name.clone(), v.default.clone()))
            .collect();
        self.next_id += 1;
        let id = Id(self.next_id);
        self.entities.push(Entity {
            id,
            type_id,
            layer: self.default_layer,
            transform: Transform::from_xy(pos.x, pos.y),
            vars,
            velocity: Vec2::ZERO,
            on_floor: false,
            alive: true,
        });
        Some(id)
    }

    /// Помечает экземпляр удалённым. Из списка он уйдёт в конце кадра,
    /// так что можно спокойно удалять внутри обхода.
    pub fn destroy(&mut self, id: Id) {
        if let Some(e) = self.entities.iter_mut().find(|e| e.id == id) {
            e.alive = false;
        }
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        self.log.push(msg.into());
    }

    pub fn restart(&mut self) {
        self.requests.push(Request::Restart);
    }

    pub fn go_to(&mut self, scene: Id) {
        self.requests.push(Request::GoTo(scene));
    }

    pub fn run_script(&mut self, script: &str, function: &str) {
        self.requests.push(Request::RunScript {
            script: script.to_string(),
            function: function.to_string(),
        });
    }

    pub(crate) fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    pub(crate) fn sweep(&mut self) {
        self.entities.retain(|e| e.alive);
    }

}
