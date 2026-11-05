//! Ядро Rhino: данные проекта и всё, что можно сохранить в файл.
//!
//! Здесь нет окна, рендера и ввода. Только описание игры: типы объектов,
//! сцены, события и правки над ними. Поэтому ядро одинаково удобно
//! редактору, собранной игре и ИИ-агенту, который подключается по MCP.

pub mod edit;
pub mod events;
pub mod id;
pub mod math;
pub mod project;
pub mod value;

pub use edit::Edit;
pub use events::{Action, CompareOp, Condition, Event, EventSheet, Key};
pub use id::Id;
pub use math::{Aabb, Quat, Transform, Vec2, Vec3};
pub use project::{
    Animation, Behavior, Color, Instance, Layer, ObjectType, Project, Scene, Settings, VariableDef, Visual,
};
pub use value::Value;
