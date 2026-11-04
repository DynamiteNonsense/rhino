//! Rust-скрипты. Это обычный код, который получает тот же `World`,
//! что и события, и может делать с ним всё то же самое и больше.
//!
//! ```ignore
//! #[derive(Default)]
//! pub struct Spinner;
//!
//! impl Script for Spinner {
//!     fn update(&mut self, world: &mut World, dt: f32) {
//!         let Some(coin) = world.type_id("Монета") else { return };
//!         for id in world.ids_of(coin) {
//!             if let Some(e) = world.get_mut(id) {
//!                 let a = e.transform.angle() + dt;
//!                 e.transform.set_angle(a);
//!             }
//!         }
//!     }
//! }
//! ```

use std::collections::BTreeMap;

use crate::world::World;

pub trait Script: Send {
    /// Один раз при загрузке сцены.
    fn start(&mut self, _world: &mut World) {}

    /// Каждый кадр, после поведений и до событий.
    fn update(&mut self, _world: &mut World, _dt: f32) {}

    /// Вызов из листа событий действием «Вызвать Rust-скрипт».
    fn call(&mut self, _function: &str, _world: &mut World) {}
}

pub type ScriptFactory = fn() -> Box<dyn Script>;

fn make<T: Script + Default + 'static>() -> Box<dyn Script> {
    Box::new(T::default())
}

/// Список скриптов, которые знает игра. Заполняется в `src/scripts/mod.rs`
/// проекта, редактор дописывает туда строки сам.
#[derive(Clone, Default)]
pub struct ScriptRegistry {
    map: BTreeMap<String, ScriptFactory>,
}

impl ScriptRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<T: Script + Default + 'static>(&mut self, name: &str) -> &mut Self {
        self.map.insert(name.to_string(), make::<T>);
        self
    }

    pub fn register(&mut self, name: &str, factory: ScriptFactory) -> &mut Self {
        self.map.insert(name.to_string(), factory);
        self
    }

    pub fn names(&self) -> Vec<String> {
        self.map.keys().cloned().collect()
    }

    pub fn create(&self, name: &str) -> Option<Box<dyn Script>> {
        self.map.get(name).map(|f| f())
    }
}
