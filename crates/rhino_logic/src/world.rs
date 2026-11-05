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
    pub anim: AnimState,
}

/// Что сейчас показывает анимированный спрайт. У неанимированных объектов
/// имя пустое и состояние просто не используется.
#[derive(Clone, Debug)]
pub struct AnimState {
    pub name: String,
    pub frame: usize,
    /// Сколько секунд показывается текущий кадр.
    pub time: f32,
    /// Множитель скорости: 2.0 играет вдвое быстрее, 0.0 ставит на паузу.
    pub speed: f32,
    /// Неповторяющаяся анимация дошла до конца и стоит на последнем кадре.
    pub stopped: bool,
    /// Анимация закончилась именно в этом кадре. Живёт один кадр,
    /// на нём держится условие «Анимация закончилась».
    pub just_finished: bool,
}

impl AnimState {
    fn start(name: &str) -> Self {
        Self {
            name: name.to_string(),
            frame: 0,
            time: 0.0,
            speed: 1.0,
            stopped: false,
            just_finished: false,
        }
    }

    fn for_type(ty: &ObjectType) -> Self {
        Self::start(ty.animations.first().map(|a| a.name.as_str()).unwrap_or(""))
    }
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
    /// Предупреждения, которые уже были в консоли. Нужны, чтобы ошибка
    /// в событии «Каждый кадр» не засыпала консоль одинаковыми строками.
    warned: HashSet<String>,
    /// Центр камеры в координатах сцены.
    pub camera: Vec2,
    /// Сколько сцены видно за раз. Берётся из размера окна в настройках проекта,
    /// как в Construct: сцена может быть больше окна, тогда камера по ней ездит.
    pub view_size: Vec2,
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
                    anim: AnimState::for_type(ty),
                })
            })
            .collect();

        let mut world = World {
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
            warned: HashSet::new(),
            camera: Vec2::ZERO,
            view_size: Vec2::new(project.settings.window[0] as f32, project.settings.window[1] as f32)
                .max(Vec2::splat(16.0)),
        };
        // Камера стартует в левом верхнем углу сцены, как в Construct. Но если
        // кто-то с поведением «Камера следит» уже стоит на сцене, сразу смотрим
        // на него, иначе в первую секунду камера плыла бы через весь уровень.
        let followed = world
            .entities()
            .find(|e| world.has_behavior(e.type_id, |b| matches!(b, Behavior::ScrollTo { .. })))
            .map(|e| e.transform.xy());
        world.camera = followed.unwrap_or(world.view_size * 0.5);
        world.clamp_camera();
        world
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
        let anim = AnimState::for_type(ty);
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
            anim,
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

    /// Как `log`, но одно и то же сообщение пишется только один раз за сцену.
    pub fn warn_once(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.warned.insert(msg.clone()) {
            self.log.push(msg);
        }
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

    // ---------- Камера ----------

    /// Ставит центр камеры. Края сцены камера не переходит:
    /// если сцена меньше окна, она просто стоит по центру.
    pub fn set_camera(&mut self, center: Vec2) {
        self.camera = center;
        self.clamp_camera();
    }

    /// Прямоугольник сцены, который сейчас виден.
    pub fn camera_view(&self) -> Aabb {
        Aabb::from_center(self.camera, self.view_size)
    }

    pub(crate) fn clamp_camera(&mut self) {
        let half = self.view_size * 0.5;
        let clamp_axis = |c: f32, half: f32, size: f32| {
            if size <= half * 2.0 {
                size * 0.5
            } else {
                c.clamp(half, size - half)
            }
        };
        self.camera = Vec2::new(
            clamp_axis(self.camera.x, half.x, self.scene_size.x),
            clamp_axis(self.camera.y, half.y, self.scene_size.y),
        );
    }

    // ---------- Анимации ----------

    /// Имя анимации, которая сейчас играет. Пустая строка, если объект не анимирован.
    pub fn animation(&self, id: Id) -> &str {
        self.get(id).map(|e| e.anim.name.as_str()).unwrap_or("")
    }

    pub fn is_playing(&self, id: Id, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        self.get(id)
            .map(|e| !e.anim.stopped && e.anim.name.to_lowercase() == name)
            .unwrap_or(false)
    }

    /// Закончилась ли анимация в этом кадре. Пустое имя подходит под любую.
    pub fn animation_finished(&self, id: Id, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        self.get(id)
            .map(|e| e.anim.just_finished && (name.is_empty() || e.anim.name.to_lowercase() == name))
            .unwrap_or(false)
    }

    /// Включает анимацию по имени. Если она уже играет, ничего не меняется,
    /// иначе персонаж, которому каждый кадр говорят «беги», застрял бы на первом кадре.
    /// Возвращает false, если у типа такой анимации нет.
    pub fn set_animation(&mut self, id: Id, name: &str) -> bool {
        let Some(type_id) = self.get(id).map(|e| e.type_id) else {
            return false;
        };
        let Some(found) = self
            .types
            .get(&type_id)
            .and_then(|t| t.animation(name))
            .map(|a| a.name.clone())
        else {
            return false;
        };
        if let Some(e) = self.get_mut(id) {
            if e.anim.name != found || e.anim.stopped {
                let speed = e.anim.speed;
                e.anim = AnimState::start(&found);
                e.anim.speed = speed;
            }
        }
        true
    }

    /// Запускает текущую анимацию с первого кадра.
    pub fn restart_animation(&mut self, id: Id) {
        if let Some(e) = self.get_mut(id) {
            let speed = e.anim.speed;
            e.anim = AnimState::start(&e.anim.name.clone());
            e.anim.speed = speed;
        }
    }

    pub fn set_animation_speed(&mut self, id: Id, speed: f32) {
        if let Some(e) = self.get_mut(id) {
            e.anim.speed = speed.max(0.0);
        }
    }

    /// Отражение по горизонтали хранится знаком масштаба по X.
    /// Размер и столкновения от этого не меняются, они считаются по модулю.
    pub fn set_mirrored(&mut self, id: Id, mirrored: bool) {
        if let Some(e) = self.get_mut(id) {
            let x = e.transform.scale.x.abs();
            e.transform.scale.x = if mirrored { -x } else { x };
        }
    }

    pub fn is_mirrored(&self, id: Id) -> bool {
        self.get(id).map(|e| e.transform.scale.x < 0.0).unwrap_or(false)
    }

    /// Какую картинку показать для экземпляра прямо сейчас.
    pub fn frame_image(&self, e: &Entity) -> Option<&str> {
        let ty = self.types.get(&e.type_id)?;
        if ty.animated() {
            if let Some(a) = ty.animation(&e.anim.name) {
                if !a.frames.is_empty() {
                    let i = e.anim.frame.min(a.frames.len() - 1);
                    return Some(a.frames[i].as_str());
                }
            }
        }
        ty.idle_image()
    }

    /// Двигает кадры всех анимаций. Вызывается в начале кадра игры,
    /// поэтому события в этом же кадре видят свежий `just_finished`.
    pub(crate) fn step_animations(&mut self, dt: f32) {
        let types = &self.types;
        for e in self.entities.iter_mut().filter(|e| e.alive) {
            e.anim.just_finished = false;
            let Some(ty) = types.get(&e.type_id) else { continue };
            if !ty.animated() || e.anim.stopped {
                continue;
            }
            let Some(a) = ty.animation(&e.anim.name) else { continue };
            let count = a.frames.len();
            if count == 0 || a.fps <= 0.0 {
                continue;
            }
            let period = 1.0 / a.fps;
            e.anim.time += dt * e.anim.speed;
            while e.anim.time >= period {
                e.anim.time -= period;
                if e.anim.frame + 1 < count {
                    e.anim.frame += 1;
                } else if a.looping {
                    e.anim.frame = 0;
                } else {
                    e.anim.frame = count - 1;
                    e.anim.time = 0.0;
                    e.anim.stopped = true;
                    e.anim.just_finished = true;
                    break;
                }
            }
        }
    }

    pub(crate) fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    pub(crate) fn sweep(&mut self) {
        self.entities.retain(|e| e.alive);
    }

}
