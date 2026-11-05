//! Исполнение листа событий с отбором экземпляров, как в Construct.

use std::collections::HashMap;

use rhino_core::{Action, Condition, Event, EventSheet, Id, Value, Vec2};

use crate::world::World;

/// Для каждого типа хранит отобранные экземпляры. Если типа в таблице нет,
/// значит его ещё никто не фильтровал, и действия применяются ко всем.
type Picks = HashMap<Id, Vec<Id>>;

#[derive(Default)]
pub struct EventRunner {
    timers: HashMap<Id, f64>,
}

impl EventRunner {
    pub fn reset(&mut self) {
        self.timers.clear();
    }

    pub fn run(&mut self, sheet: &EventSheet, world: &mut World, first_tick: bool) {
        let root = Picks::new();
        for ev in &sheet.events {
            self.run_event(ev, world, &root, first_tick);
        }
    }

    fn run_event(&mut self, ev: &Event, world: &mut World, parent: &Picks, first_tick: bool) {
        if !ev.enabled {
            return;
        }
        let mut picks = parent.clone();
        for c in &ev.conditions {
            if !self.check(c, ev.id, world, &mut picks, first_tick) {
                return;
            }
        }
        for a in &ev.actions {
            act(a, world, &picks);
        }
        for child in &ev.children {
            self.run_event(child, world, &picks, first_tick);
        }
    }

    fn check(
        &mut self,
        c: &Condition,
        event_id: Id,
        world: &mut World,
        picks: &mut Picks,
        first_tick: bool,
    ) -> bool {
        match c {
            Condition::OnStart => first_tick,
            Condition::EveryTick => true,
            Condition::Every { seconds } => {
                let last = self.timers.entry(event_id).or_insert(0.0);
                if world.time - *last >= *seconds as f64 {
                    *last = world.time;
                    true
                } else {
                    false
                }
            }
            Condition::KeyDown { key } => world.input.is_down(*key),
            Condition::KeyPressed { key } => world.input.just_pressed(*key),
            Condition::MouseClicked => world.input.clicked,
            Condition::ClickedOn { object } => {
                if !world.input.clicked {
                    return false;
                }
                let mouse = world.input.mouse;
                let hit: Vec<Id> = picked(world, picks, *object)
                    .into_iter()
                    .filter(|id| world.aabb(*id).map(|b| b.contains(mouse)).unwrap_or(false))
                    .collect();
                narrow(picks, *object, hit)
            }
            Condition::Collides { object, other } => {
                let a_list = picked(world, picks, *object);
                let b_list = picked(world, picks, *other);
                let mut pa: Vec<Id> = Vec::new();
                let mut pb: Vec<Id> = Vec::new();
                for a in &a_list {
                    for b in &b_list {
                        if a != b && world.overlaps(*a, *b) {
                            if !pa.contains(a) {
                                pa.push(*a);
                            }
                            if !pb.contains(b) {
                                pb.push(*b);
                            }
                        }
                    }
                }
                if pa.is_empty() {
                    return false;
                }
                if object == other {
                    for b in pb {
                        if !pa.contains(&b) {
                            pa.push(b);
                        }
                    }
                    picks.insert(*object, pa);
                } else {
                    picks.insert(*object, pa);
                    picks.insert(*other, pb);
                }
                true
            }
            Condition::CompareVar {
                object,
                var,
                op,
                value,
            } => {
                let hit: Vec<Id> = picked(world, picks, *object)
                    .into_iter()
                    .filter(|id| op.test(&world.var(*id, var), value))
                    .collect();
                narrow(picks, *object, hit)
            }
            Condition::CountIs { object, op, value } => {
                let n = picked(world, picks, *object).len() as f64;
                op.test_f64(n, *value as f64)
            }
            Condition::IsPlaying { object, animation } => {
                let hit: Vec<Id> = picked(world, picks, *object)
                    .into_iter()
                    .filter(|id| world.is_playing(*id, animation))
                    .collect();
                narrow(picks, *object, hit)
            }
            Condition::AnimationFinished { object, animation } => {
                let hit: Vec<Id> = picked(world, picks, *object)
                    .into_iter()
                    .filter(|id| world.animation_finished(*id, animation))
                    .collect();
                narrow(picks, *object, hit)
            }
        }
    }
}

fn picked(world: &World, picks: &Picks, object: Id) -> Vec<Id> {
    match picks.get(&object) {
        Some(list) => list
            .iter()
            .copied()
            .filter(|id| world.get(*id).is_some())
            .collect(),
        None => world.ids_of(object),
    }
}

fn narrow(picks: &mut Picks, object: Id, hit: Vec<Id>) -> bool {
    let ok = !hit.is_empty();
    picks.insert(object, hit);
    ok
}

fn act(a: &Action, world: &mut World, picks: &Picks) {
    match a {
        Action::MoveBy { object, dx, dy } => {
            for id in picked(world, picks, *object) {
                if let Some(e) = world.get_mut(id) {
                    e.transform.position.x += dx;
                    e.transform.position.y += dy;
                }
            }
        }
        Action::SetPosition { object, x, y } => {
            for id in picked(world, picks, *object) {
                if let Some(e) = world.get_mut(id) {
                    e.transform.set_xy(Vec2::new(*x, *y));
                }
            }
        }
        Action::RotateBy { object, degrees } => {
            for id in picked(world, picks, *object) {
                if let Some(e) = world.get_mut(id) {
                    let a = e.transform.angle() + degrees.to_radians();
                    e.transform.set_angle(a);
                }
            }
        }
        Action::SetAngle { object, degrees } => {
            for id in picked(world, picks, *object) {
                if let Some(e) = world.get_mut(id) {
                    e.transform.set_angle(degrees.to_radians());
                }
            }
        }
        Action::SetVar { object, var, value } => {
            for id in picked(world, picks, *object) {
                world.set_var(id, var, value.clone());
            }
        }
        Action::AddVar { object, var, amount } => {
            for id in picked(world, picks, *object) {
                let current = world.var(id, var).as_f64().unwrap_or(0.0);
                world.set_var(id, var, Value::Number(current + *amount as f64));
            }
        }
        Action::Spawn { object, x, y } => {
            world.spawn(*object, Vec2::new(*x, *y));
        }
        Action::SpawnAt { object, at } => {
            for id in picked(world, picks, *at) {
                let Some((pos, angle)) = world.get(id).map(|e| (e.transform.xy(), e.transform.angle())) else {
                    continue;
                };
                if let Some(new_id) = world.spawn(*object, pos) {
                    if let Some(e) = world.get_mut(new_id) {
                        e.transform.set_angle(angle);
                    }
                }
            }
        }
        Action::Destroy { object } => {
            for id in picked(world, picks, *object) {
                world.destroy(id);
            }
        }
        Action::RestartScene => world.restart(),
        Action::GoToScene { scene } => world.go_to(*scene),
        Action::Log { text } => world.log(text.clone()),
        Action::RunScript { script, function } => world.run_script(script, function),
        Action::SetAnimation { object, animation } => {
            let mut missing = false;
            for id in picked(world, picks, *object) {
                missing |= !world.set_animation(id, animation);
            }
            if missing {
                let name = world
                    .object_type(*object)
                    .map(|t| t.name.clone())
                    .unwrap_or_default();
                // Пишем в консоль один раз, а не на каждый кадр и экземпляр.
                world.warn_once(format!("У «{name}» нет анимации «{animation}»"));
            }
        }
        Action::ScrollTo { x, y } => world.set_camera(Vec2::new(*x, *y)),
        Action::SetMirrored { object, mirrored } => {
            for id in picked(world, picks, *object) {
                world.set_mirrored(id, *mirrored);
            }
        }
    }
}
