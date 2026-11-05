//! Правки проекта. Это единственный способ что-то в нём поменять.
//!
//! Через правки работают все: редактор, когда вы тащите объект мышью,
//! ИИ-агент по MCP и встроенный ассистент. Благодаря этому отмена
//! действий одна на всех, а ИИ не может сделать то, чего не может человек.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::events::{Action, Condition, Event};
use crate::id::Id;
use crate::math::{Transform, Vec2};
use crate::project::{Animation, Behavior, Instance, Project, VariableDef, Visual};
use crate::value::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Edit {
    CreateObjectType {
        name: String,
        #[serde(default)]
        visual: Option<Visual>,
        #[serde(default)]
        size: Option<Vec2>,
    },
    UpdateObjectType {
        id: Id,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        visual: Option<Visual>,
        #[serde(default)]
        size: Option<Vec2>,
    },
    DeleteObjectType {
        id: Id,
    },
    /// Заменяет весь список анимаций типа. Список целиком проще и для
    /// редактора, и для агента, чем десяток мелких правок про кадры.
    SetAnimations {
        object: Id,
        animations: Vec<Animation>,
    },
    AddBehavior {
        object: Id,
        behavior: Behavior,
    },
    UpdateBehavior {
        object: Id,
        index: usize,
        behavior: Behavior,
    },
    RemoveBehavior {
        object: Id,
        index: usize,
    },
    /// Добавляет переменную типу или меняет значение по умолчанию у существующей.
    SetVariable {
        object: Id,
        name: String,
        default: Value,
    },
    RenameVariable {
        object: Id,
        from: String,
        to: String,
    },
    RemoveVariable {
        object: Id,
        name: String,
    },
    CreateScene {
        name: String,
    },
    UpdateScene {
        scene: Id,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        size: Option<Vec2>,
        #[serde(default)]
        background: Option<crate::project::Color>,
    },
    DeleteScene {
        scene: Id,
    },
    SetStartScene {
        scene: Id,
    },
    /// Размер окна игры. Это же и область, которую видит камера.
    SetWindowSize {
        width: u32,
        height: u32,
    },
    PlaceInstance {
        scene: Id,
        object: Id,
        x: f32,
        y: f32,
        #[serde(default)]
        layer: Option<Id>,
    },
    /// Меняет только переданные поля. Угол в градусах.
    SetTransform {
        scene: Id,
        instance: Id,
        #[serde(default)]
        x: Option<f32>,
        #[serde(default)]
        y: Option<f32>,
        #[serde(default)]
        angle: Option<f32>,
        #[serde(default)]
        scale_x: Option<f32>,
        #[serde(default)]
        scale_y: Option<f32>,
    },
    SetInstanceVar {
        scene: Id,
        instance: Id,
        name: String,
        /// Пустое значение убирает переопределение, и экземпляр снова
        /// берёт значение из типа.
        #[serde(default)]
        value: Option<Value>,
    },
    DuplicateInstance {
        scene: Id,
        instance: Id,
    },
    DeleteInstance {
        scene: Id,
        instance: Id,
    },
    AddEvent {
        scene: Id,
        #[serde(default)]
        parent: Option<Id>,
        #[serde(default)]
        conditions: Vec<Condition>,
        #[serde(default)]
        actions: Vec<Action>,
        #[serde(default)]
        comment: Option<String>,
    },
    /// Заменяет событие целиком. Удобно для редактирования на месте.
    ReplaceEvent {
        scene: Id,
        event: Event,
    },
    DeleteEvent {
        scene: Id,
        event: Id,
    },
    /// Переставляет событие верхнего уровня на новую позицию.
    MoveEvent {
        scene: Id,
        event: Id,
        to_index: usize,
    },
    AttachScript {
        scene: Id,
        name: String,
    },
    DetachScript {
        scene: Id,
        name: String,
    },
}

type EditResult = Result<Option<Id>, String>;

fn no_type(id: Id) -> String {
    format!("Тип объекта {id} не найден")
}

fn no_scene(id: Id) -> String {
    format!("Сцена {id} не найдена")
}

impl Project {
    /// Применяет правку. Возвращает номер созданной сущности, если она появилась.
    ///
    /// Правка либо проходит целиком, либо не меняет ничего: все проверки
    /// делаются до изменений.
    pub fn apply(&mut self, edit: Edit) -> EditResult {
        match edit {
            Edit::CreateObjectType { name, visual, size } => {
                let visual = visual.unwrap_or(Visual::Rect {
                    color: crate::project::Color::rgb(140, 160, 200),
                });
                let size = size.unwrap_or(Vec2::new(64.0, 64.0));
                Ok(Some(self.add_type(&name, visual, size)))
            }
            Edit::UpdateObjectType {
                id,
                name,
                visual,
                size,
            } => {
                if let Some(n) = &name {
                    if n.trim().is_empty() {
                        return Err("Имя типа не может быть пустым".into());
                    }
                    if let Some(other) = self.type_by_name(n) {
                        if other.id != id {
                            return Err(format!("Тип с именем «{n}» уже есть"));
                        }
                    }
                }
                let t = self.object_type_mut(id).ok_or_else(|| no_type(id))?;
                if let Some(n) = name {
                    t.name = n;
                }
                if let Some(v) = visual {
                    t.visual = v;
                }
                if let Some(s) = size {
                    t.size = s.max(Vec2::splat(1.0));
                }
                Ok(None)
            }
            Edit::DeleteObjectType { id } => {
                if self.object_type(id).is_none() {
                    return Err(no_type(id));
                }
                self.object_types.retain(|t| t.id != id);
                for scene in &mut self.scenes {
                    scene.instances.retain(|i| i.type_id != id);
                }
                Ok(None)
            }
            Edit::SetAnimations { object, animations } => {
                if self.object_type(object).is_none() {
                    return Err(no_type(object));
                }
                let mut seen: Vec<String> = Vec::new();
                for a in &animations {
                    let key = a.name.trim().to_lowercase();
                    if key.is_empty() {
                        return Err("У анимации должно быть имя".into());
                    }
                    if seen.contains(&key) {
                        return Err(format!("Анимация «{}» встречается дважды", a.name.trim()));
                    }
                    if !(a.fps > 0.0) {
                        return Err(format!("У анимации «{}» скорость должна быть больше нуля", a.name.trim()));
                    }
                    seen.push(key);
                }
                let t = self.object_type_mut(object).ok_or_else(|| no_type(object))?;
                t.animations = animations
                    .into_iter()
                    .map(|mut a| {
                        a.name = a.name.trim().to_string();
                        a.fps = a.fps.min(240.0);
                        a
                    })
                    .collect();
                Ok(None)
            }
            Edit::AddBehavior { object, behavior } => {
                let t = self.object_type_mut(object).ok_or_else(|| no_type(object))?;
                if t.behaviors.iter().any(|b| b.same_kind(&behavior)) {
                    return Err(format!("У «{}» уже есть поведение «{}»", t.name, behavior.title()));
                }
                t.behaviors.push(behavior);
                Ok(None)
            }
            Edit::UpdateBehavior {
                object,
                index,
                behavior,
            } => {
                let t = self.object_type_mut(object).ok_or_else(|| no_type(object))?;
                let slot = t
                    .behaviors
                    .get_mut(index)
                    .ok_or_else(|| format!("У типа нет поведения №{index}"))?;
                *slot = behavior;
                Ok(None)
            }
            Edit::RemoveBehavior { object, index } => {
                let t = self.object_type_mut(object).ok_or_else(|| no_type(object))?;
                if index >= t.behaviors.len() {
                    return Err(format!("У типа нет поведения №{index}"));
                }
                t.behaviors.remove(index);
                Ok(None)
            }
            Edit::SetVariable {
                object,
                name,
                default,
            } => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    return Err("Имя переменной не может быть пустым".into());
                }
                let t = self.object_type_mut(object).ok_or_else(|| no_type(object))?;
                match t.variables.iter_mut().find(|v| v.name == name) {
                    Some(v) => v.default = default,
                    None => t.variables.push(VariableDef { name, default }),
                }
                Ok(None)
            }
            Edit::RenameVariable { object, from, to } => {
                let to = to.trim().to_string();
                if to.is_empty() {
                    return Err("Имя переменной не может быть пустым".into());
                }
                let t = self.object_type_mut(object).ok_or_else(|| no_type(object))?;
                if t.variables.iter().any(|v| v.name == to) {
                    return Err(format!("Переменная «{to}» уже есть"));
                }
                let v = t
                    .variables
                    .iter_mut()
                    .find(|v| v.name == from)
                    .ok_or_else(|| format!("Нет переменной «{from}»"))?;
                v.name = to.clone();
                // Переносим переопределения у экземпляров, чтобы они не потерялись.
                for scene in &mut self.scenes {
                    for inst in scene.instances.iter_mut().filter(|i| i.type_id == object) {
                        if let Some(val) = inst.variables.remove(&from) {
                            inst.variables.insert(to.clone(), val);
                        }
                    }
                }
                Ok(None)
            }
            Edit::RemoveVariable { object, name } => {
                let t = self.object_type_mut(object).ok_or_else(|| no_type(object))?;
                t.variables.retain(|v| v.name != name);
                for scene in &mut self.scenes {
                    for inst in scene.instances.iter_mut().filter(|i| i.type_id == object) {
                        inst.variables.remove(&name);
                    }
                }
                Ok(None)
            }
            Edit::CreateScene { name } => Ok(Some(self.new_scene(&name))),
            Edit::UpdateScene {
                scene,
                name,
                size,
                background,
            } => {
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                if let Some(n) = name {
                    s.name = n;
                }
                if let Some(sz) = size {
                    s.size = sz.max(Vec2::splat(16.0));
                }
                if let Some(bg) = background {
                    s.background = bg;
                }
                Ok(None)
            }
            Edit::DeleteScene { scene } => {
                if self.scenes.len() <= 1 {
                    return Err("Нельзя удалить последнюю сцену".into());
                }
                if self.scene(scene).is_none() {
                    return Err(no_scene(scene));
                }
                self.scenes.retain(|s| s.id != scene);
                if self.start_scene == Some(scene) {
                    self.start_scene = self.scenes.first().map(|s| s.id);
                }
                Ok(None)
            }
            Edit::SetWindowSize { width, height } => {
                if !(64..=8192).contains(&width) || !(64..=8192).contains(&height) {
                    return Err("Размер окна должен быть от 64 до 8192 пикселей".into());
                }
                self.settings.window = [width, height];
                Ok(None)
            }
            Edit::SetStartScene { scene } => {
                if self.scene(scene).is_none() {
                    return Err(no_scene(scene));
                }
                self.start_scene = Some(scene);
                Ok(None)
            }
            Edit::PlaceInstance {
                scene,
                object,
                x,
                y,
                layer,
            } => {
                if self.object_type(object).is_none() {
                    return Err(no_type(object));
                }
                let id = self.fresh_id();
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                let layer = layer
                    .filter(|l| s.layers.iter().any(|x| x.id == *l))
                    .unwrap_or_else(|| s.first_layer());
                s.instances.push(Instance {
                    id,
                    type_id: object,
                    layer,
                    transform: Transform::from_xy(x, y),
                    variables: BTreeMap::new(),
                });
                Ok(Some(id))
            }
            Edit::SetTransform {
                scene,
                instance,
                x,
                y,
                angle,
                scale_x,
                scale_y,
            } => {
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                let i = s
                    .instance_mut(instance)
                    .ok_or_else(|| format!("Экземпляр {instance} не найден"))?;
                let t = &mut i.transform;
                if let Some(v) = x {
                    t.position.x = v;
                }
                if let Some(v) = y {
                    t.position.y = v;
                }
                if let Some(deg) = angle {
                    t.set_angle(deg.to_radians());
                }
                if let Some(v) = scale_x {
                    t.scale.x = v;
                }
                if let Some(v) = scale_y {
                    t.scale.y = v;
                }
                Ok(None)
            }
            Edit::SetInstanceVar {
                scene,
                instance,
                name,
                value,
            } => {
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                let i = s
                    .instance_mut(instance)
                    .ok_or_else(|| format!("Экземпляр {instance} не найден"))?;
                match value {
                    Some(v) => {
                        i.variables.insert(name, v);
                    }
                    None => {
                        i.variables.remove(&name);
                    }
                }
                Ok(None)
            }
            Edit::DuplicateInstance { scene, instance } => {
                let id = self.fresh_id();
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                let mut copy = s
                    .instance(instance)
                    .cloned()
                    .ok_or_else(|| format!("Экземпляр {instance} не найден"))?;
                copy.id = id;
                copy.transform.position.x += 16.0;
                copy.transform.position.y += 16.0;
                s.instances.push(copy);
                Ok(Some(id))
            }
            Edit::DeleteInstance { scene, instance } => {
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                let before = s.instances.len();
                s.instances.retain(|i| i.id != instance);
                if s.instances.len() == before {
                    return Err(format!("Экземпляр {instance} не найден"));
                }
                Ok(None)
            }
            Edit::AddEvent {
                scene,
                parent,
                conditions,
                actions,
                comment,
            } => {
                if self.scene(scene).is_none() {
                    return Err(no_scene(scene));
                }
                let id = self.fresh_id();
                let mut event = Event::new(id);
                event.conditions = conditions;
                event.actions = actions;
                event.comment = comment;
                let s = self.scene_mut(scene).unwrap();
                match parent {
                    Some(pid) => s
                        .events
                        .find_mut(pid)
                        .ok_or_else(|| format!("Событие {pid} не найдено"))?
                        .children
                        .push(event),
                    None => s.events.events.push(event),
                }
                Ok(Some(id))
            }
            Edit::ReplaceEvent { scene, mut event } => {
                if self.scene(scene).is_none() {
                    return Err(no_scene(scene));
                }
                // Новые подсобытия могут прийти без номеров, выдаём их здесь.
                let mut counter = self.next_id;
                event.assign_ids(&mut || {
                    counter += 1;
                    Id(counter)
                });
                self.next_id = counter;
                let s = self.scene_mut(scene).unwrap();
                let slot = s
                    .events
                    .find_mut(event.id)
                    .ok_or_else(|| format!("Событие {} не найдено", event.id))?;
                *slot = event;
                Ok(None)
            }
            Edit::DeleteEvent { scene, event } => {
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                s.events
                    .remove(event)
                    .map(|_| None)
                    .ok_or_else(|| format!("Событие {event} не найдено"))
            }
            Edit::MoveEvent {
                scene,
                event,
                to_index,
            } => {
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                let list = &mut s.events.events;
                let from = list
                    .iter()
                    .position(|e| e.id == event)
                    .ok_or_else(|| format!("Событие {event} не на верхнем уровне"))?;
                let ev = list.remove(from);
                let to = to_index.min(list.len());
                list.insert(to, ev);
                Ok(None)
            }
            Edit::AttachScript { scene, name } => {
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                let name = name.trim().to_string();
                if name.is_empty() {
                    return Err("Имя скрипта пустое".into());
                }
                if !s.scripts.contains(&name) {
                    s.scripts.push(name);
                }
                Ok(None)
            }
            Edit::DetachScript { scene, name } => {
                let s = self.scene_mut(scene).ok_or_else(|| no_scene(scene))?;
                s.scripts.retain(|n| *n != name);
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_roundtrip_through_json() {
        let p = Project::example();
        let text = serde_json::to_string(&p).unwrap();
        let back: Project = serde_json::from_str(&text).unwrap();
        assert_eq!(p, back);
    }

    #[test]
    fn place_and_delete_instance() {
        let mut p = Project::example();
        let scene = p.start_scene.unwrap();
        let ty = p.object_types[0].id;
        let id = p
            .apply(Edit::PlaceInstance {
                scene,
                object: ty,
                x: 10.0,
                y: 20.0,
                layer: None,
            })
            .unwrap()
            .unwrap();
        assert!(p.scene(scene).unwrap().instance(id).is_some());
        p.apply(Edit::DeleteInstance { scene, instance: id }).unwrap();
        assert!(p.scene(scene).unwrap().instance(id).is_none());
    }

    #[test]
    fn animations_are_validated() {
        let mut p = Project::example();
        let ty = p.object_types[0].id;
        let mut run = Animation::new("Бег");
        run.frames = vec!["a.png".into(), "b.png".into()];
        p.apply(Edit::SetAnimations { object: ty, animations: vec![run.clone()] }).unwrap();
        assert_eq!(p.object_type(ty).unwrap().animations.len(), 1);
        assert!(p.object_type(ty).unwrap().animation("бег").is_some());

        // Повтор имени без учёта регистра отклоняется, и старый список остаётся.
        let twin = Animation::new("БЕГ");
        let err = p.apply(Edit::SetAnimations { object: ty, animations: vec![run, twin] });
        assert!(err.is_err());
        assert_eq!(p.object_type(ty).unwrap().animations.len(), 1);
    }

    #[test]
    fn window_size_has_sane_limits() {
        let mut p = Project::example();
        p.apply(Edit::SetWindowSize { width: 640, height: 360 }).unwrap();
        assert_eq!(p.settings.window, [640, 360]);
        assert!(p.apply(Edit::SetWindowSize { width: 0, height: 360 }).is_err());
        assert_eq!(p.settings.window, [640, 360]);
    }

    #[test]
    fn old_projects_load_without_animations() {
        let json = r#"{"id":1,"name":"Ящик","visual":{"kind":"rect","color":[1,2,3,255]},"size":[10,10]}"#;
        let t: crate::project::ObjectType = serde_json::from_str(json).unwrap();
        assert!(t.animations.is_empty());
    }

    #[test]
    fn edit_parses_from_agent_json() {
        let json = r#"{"op":"add_event","scene":1,"conditions":[{"kind":"key_pressed","key":"Space"}],"actions":[{"kind":"log","text":"прыжок"}]}"#;
        let edit: Edit = serde_json::from_str(json).unwrap();
        assert!(matches!(edit, Edit::AddEvent { .. }));
    }
}
