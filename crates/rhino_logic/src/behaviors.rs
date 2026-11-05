//! Встроенные поведения. Каждое делает одну понятную вещь,
//! их можно комбинировать на одном типе.

use rhino_core::{Aabb, Behavior, Id, Key, Vec2};

use crate::world::{Entity, World};

const LEFT: [Key; 2] = [Key::Left, Key::A];
const RIGHT: [Key; 2] = [Key::Right, Key::D];
const UP: [Key; 2] = [Key::Up, Key::W];
const DOWN: [Key; 2] = [Key::Down, Key::S];
const JUMP: [Key; 3] = [Key::Up, Key::W, Key::Space];

pub fn step(world: &mut World, dt: f32) {
    // Твёрдые объекты собираем заранее: дальше мир будет меняться,
    // а держать на него ссылку во время изменений нельзя.
    let solids: Vec<(Id, Aabb)> = world
        .entities()
        .filter(|e| world.has_behavior(e.type_id, |b| matches!(b, Behavior::Solid)))
        .map(|e| (e.id, world.entity_aabb(e)))
        .collect();

    let ids: Vec<(Id, Id)> = world.entities().map(|e| (e.id, e.type_id)).collect();

    for (id, type_id) in ids {
        let Some(behaviors) = world.object_type(type_id).map(|t| t.behaviors.clone()) else {
            continue;
        };
        for b in &behaviors {
            apply(world, id, b, &solids, dt);
        }
    }
}

fn approach(current: f32, target: f32, step: f32) -> f32 {
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

fn axis(world: &World, neg: &[Key], pos: &[Key]) -> f32 {
    let n = world.input.any_down(neg) as i32;
    let p = world.input.any_down(pos) as i32;
    (p - n) as f32
}

fn apply(world: &mut World, id: Id, behavior: &Behavior, solids: &[(Id, Aabb)], dt: f32) {
    let Some(size) = world.get(id).map(|e| world.size_of(e)) else {
        return;
    };
    let scene = world.scene_size;

    match *behavior {
        Behavior::Platform {
            max_speed,
            acceleration,
            jump_strength,
            gravity,
        } => {
            let dir = axis(world, &LEFT, &RIGHT);
            let jump = world.input.any_pressed(&JUMP);
            let Some(e) = world.get_mut(id) else { return };
            if dir != 0.0 {
                e.velocity.x = approach(e.velocity.x, dir * max_speed, acceleration * dt);
            } else {
                // Тормозим быстрее, чем разгоняемся: так управление ощущается точнее.
                e.velocity.x = approach(e.velocity.x, 0.0, acceleration * 2.0 * dt);
            }
            if jump && e.on_floor {
                e.velocity.y = -jump_strength;
            }
            e.velocity.y = (e.velocity.y + gravity * dt).min(gravity);
            move_and_collide(e, size, solids, dt);
        }
        Behavior::EightDirection { max_speed } => {
            let dir = Vec2::new(axis(world, &LEFT, &RIGHT), axis(world, &UP, &DOWN));
            let Some(e) = world.get_mut(id) else { return };
            e.velocity = dir.normalize_or_zero() * max_speed;
            if dir != Vec2::ZERO {
                e.transform.set_angle(dir.y.atan2(dir.x));
            }
            move_and_collide(e, size, solids, dt);
        }
        Behavior::Bullet { speed } => {
            let Some(e) = world.get_mut(id) else { return };
            let a = e.transform.angle();
            e.transform.position.x += a.cos() * speed * dt;
            e.transform.position.y += a.sin() * speed * dt;
        }
        Behavior::Rotate { speed } => {
            let Some(e) = world.get_mut(id) else { return };
            let a = e.transform.angle() + speed.to_radians() * dt;
            e.transform.set_angle(a);
        }
        Behavior::BoundToScene => {
            let Some(e) = world.get_mut(id) else { return };
            let half = size * 0.5;
            let p = e.transform.xy().clamp(half, (scene - half).max(half));
            e.transform.set_xy(p);
        }
        Behavior::DestroyOutside => {
            let margin = 200.0;
            let outside = world
                .get(id)
                .map(|e| {
                    let b = world.entity_aabb(e);
                    b.max.x < -margin
                        || b.max.y < -margin
                        || b.min.x > scene.x + margin
                        || b.min.y > scene.y + margin
                })
                .unwrap_or(false);
            if outside {
                world.destroy(id);
            }
        }
        Behavior::ScrollTo { lag } => {
            let Some(target) = world.get(id).map(|e| e.transform.xy()) else { return };
            if lag <= 0.0 {
                world.camera = target;
            } else {
                // Экспоненциальное догоняние: плавно и не зависит от частоты кадров.
                let k = 1.0 - (-dt / lag).exp();
                world.camera += (target - world.camera) * k;
            }
            // Края сцены проверяются один раз в конце кадра, в Game::step.
        }
        Behavior::Solid => {}
    }
}

/// Двигаем сначала по X, потом по Y, и после каждого шага выталкиваем
/// объект из твёрдых. Просто и предсказуемо, для платформера хватает.
fn move_and_collide(e: &mut Entity, size: Vec2, solids: &[(Id, Aabb)], dt: f32) {
    let half = size * 0.5;
    e.on_floor = false;

    e.transform.position.x += e.velocity.x * dt;
    for (sid, s) in solids {
        if *sid == e.id {
            continue;
        }
        let b = Aabb::from_center(e.transform.xy(), size);
        if b.intersects(s) {
            if e.velocity.x > 0.0 {
                e.transform.position.x = s.min.x - half.x;
            } else if e.velocity.x < 0.0 {
                e.transform.position.x = s.max.x + half.x;
            }
            e.velocity.x = 0.0;
        }
    }

    e.transform.position.y += e.velocity.y * dt;
    for (sid, s) in solids {
        if *sid == e.id {
            continue;
        }
        let b = Aabb::from_center(e.transform.xy(), size);
        if b.intersects(s) {
            if e.velocity.y > 0.0 {
                // Ось Y смотрит вниз, так что положительная скорость означает падение.
                e.transform.position.y = s.min.y - half.y;
                e.on_floor = true;
            } else if e.velocity.y < 0.0 {
                e.transform.position.y = s.max.y + half.y;
            }
            e.velocity.y = 0.0;
        }
    }
}
