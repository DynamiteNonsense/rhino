//! Живая игра: мир с экземплярами, поведения, исполнение листов событий
//! и Rust-скрипты.
//!
//! Важное правило этого крейта: события и скрипты пользуются одним и тем же
//! API мира. Всё, что умеет действие «Создать объект», доступно из Rust
//! через `world.spawn`, и наоборот. Визуальная логика тут не отдельный
//! мир, а просто удобная запись тех же вызовов.

pub mod behaviors;
pub mod events;
pub mod game;
pub mod script;
pub mod world;

pub use game::Game;
pub use script::{Script, ScriptRegistry};
pub use world::{AnimState, Entity, Input, World};
