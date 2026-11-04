//! Разбор JSON-RPC 2.0 и методы протокола MCP.

use serde_json::{json, Value};

use crate::backend::Backend;
use crate::tools;

const SUPPORTED_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Это проект игрового движка Rhino. \
Начни с project_overview, чтобы увидеть типы объектов, сцены и их номера. \
Все изменения делай через инструменты: они попадают в историю отмены редактора. \
Формат правок, условий и действий смотри в edit_reference. \
Координаты в пикселях, ось Y направлена вниз, углы в градусах. \
Rust-скрипты лежат в src/scripts, после правок кода запускай build_project.";

pub struct McpServer<B: Backend> {
    backend: B,
}

impl<B: Backend> McpServer<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    /// Обрабатывает одну строку транспорта. Возвращает строку ответа
    /// или `None`, если отвечать не нужно (уведомления).
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                return Some(error(Value::Null, -32700, &format!("Не разобрал JSON: {e}")).to_string())
            }
        };
        if let Value::Array(batch) = msg {
            let replies: Vec<Value> = batch.into_iter().filter_map(|m| self.handle(m)).collect();
            return (!replies.is_empty()).then(|| Value::Array(replies).to_string());
        }
        self.handle(msg).map(|v| v.to_string())
    }

    pub fn handle(&mut self, msg: Value) -> Option<Value> {
        let method = msg.get("method").and_then(Value::as_str)?.to_string();
        // Без id это уведомление, например notifications/initialized.
        let id = msg.get("id").cloned()?;
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

        let result = match method.as_str() {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools::definitions() })),
            "tools/call" => Ok(self.call_tool(&params)),
            "resources/list" => self.resources_list(),
            "resources/read" => self.resources_read(&params),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            other => Err((-32601, format!("Метод {other} не поддерживается"))),
        };

        Some(match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err((code, message)) => error(id, code, &message),
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(SUPPORTED_VERSIONS[0]);
        let version = if SUPPORTED_VERSIONS.contains(&asked) {
            asked
        } else {
            SUPPORTED_VERSIONS[0]
        };
        json!({
            "protocolVersion": version,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "listChanged": false, "subscribe": false },
                "prompts": { "listChanged": false }
            },
            "serverInfo": { "name": "rhino", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INSTRUCTIONS
        })
    }

    fn call_tool(&mut self, params: &Value) -> Value {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let (text, is_error) = match tools::call(&mut self.backend, name, &args) {
            Ok(t) => (t, false),
            Err(e) => (e, true),
        };
        json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
    }

    fn resources_list(&mut self) -> Result<Value, (i64, String)> {
        let p = self.backend.project().map_err(|e| (-32603, e))?;
        let mut list = vec![json!({
            "uri": "rhino://project",
            "name": "Проект целиком",
            "mimeType": "application/json"
        })];
        for s in &p.scenes {
            list.push(json!({
                "uri": format!("rhino://scene/{}", s.id),
                "name": format!("Сцена «{}»", s.name),
                "mimeType": "application/json"
            }));
        }
        Ok(json!({ "resources": list }))
    }

    fn resources_read(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
        let p = self.backend.project().map_err(|e| (-32603, e))?;
        let text = if uri == "rhino://project" {
            serde_json::to_string_pretty(&p).unwrap_or_default()
        } else if let Some(id) = uri.strip_prefix("rhino://scene/") {
            let id: u64 = id.parse().map_err(|_| (-32602, "Плохой номер сцены".to_string()))?;
            let scene = p
                .scene(rhino_core::Id(id))
                .ok_or((-32602, format!("Сцены {id} нет")))?;
            serde_json::to_string_pretty(scene).unwrap_or_default()
        } else {
            return Err((-32602, format!("Неизвестный ресурс {uri}")));
        };
        Ok(json!({ "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }] }))
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
