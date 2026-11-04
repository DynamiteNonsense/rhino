//! MCP-сервер Rhino. Через него ИИ-агенты (Claude, Cursor, любой клиент MCP)
//! видят проект и меняют его теми же правками, что и человек в редакторе.
//!
//! Сервер не знает, где живёт проект. Это решает `Backend`:
//! - `ChannelBackend` передаёт запросы в открытый редактор, и правки
//!   сразу видны на экране и попадают в историю отмены;
//! - `FileBackend` работает с файлом проекта напрямую, когда редактор закрыт.

pub mod backend;
pub mod server;
pub mod tools;
pub mod transport;

pub use backend::{Backend, BridgeRequest, ChannelBackend, FileBackend};
pub use server::McpServer;
pub use transport::{serve_stdio, start_tcp, DEFAULT_PORT};
