//! Подключение внешних моделей по API и цикл агента с инструментами.
//!
//! Поддерживаются два формата, которых хватает почти на всё:
//! - OpenAI-совместимый: OpenAI, OpenRouter, Groq, DeepSeek, локальные
//!   Ollama и LM Studio;
//! - Anthropic Messages API.
//!
//! Крейт ничего не знает про движок. Инструменты ему передают снаружи,
//! редактор отдаёт сюда те же инструменты, что и MCP-серверу.

mod anthropic;
mod openai;

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    OpenAi,
    Anthropic,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    /// Ключ прямо в настройках. Удобно, но надёжнее держать его
    /// в переменной окружения и указать её имя в `api_key_env`.
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub api_key_env: String,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
}

fn default_max_tokens() -> u32 {
    4096
}

impl ProviderConfig {
    pub fn key(&self) -> Option<String> {
        if !self.api_key.trim().is_empty() {
            return Some(self.api_key.trim().to_string());
        }
        if self.api_key_env.trim().is_empty() {
            return None;
        }
        std::env::var(self.api_key_env.trim())
            .ok()
            .filter(|k| !k.trim().is_empty())
    }

    /// Готовые варианты. Модель у каждого можно поменять в настройках.
    pub fn presets() -> Vec<ProviderConfig> {
        let p = |name: &str, kind, url: &str, model: &str, env: &str| ProviderConfig {
            name: name.into(),
            kind,
            base_url: url.into(),
            model: model.into(),
            api_key: String::new(),
            api_key_env: env.into(),
            max_tokens: default_max_tokens(),
        };
        vec![
            p("Anthropic", ProviderKind::Anthropic, "https://api.anthropic.com", "claude-sonnet-4-5", "ANTHROPIC_API_KEY"),
            p("OpenAI", ProviderKind::OpenAi, "https://api.openai.com/v1", "gpt-4.1", "OPENAI_API_KEY"),
            p("OpenRouter", ProviderKind::OpenAi, "https://openrouter.ai/api/v1", "anthropic/claude-sonnet-4.5", "OPENROUTER_API_KEY"),
            p("Ollama (локально)", ProviderKind::OpenAi, "http://localhost:11434/v1", "qwen2.5-coder:14b", ""),
        ]
    }
}

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[derive(Clone, Debug)]
pub enum Message {
    User(String),
    Assistant { text: String, calls: Vec<ToolCall> },
    ToolResult { call_id: String, content: String, is_error: bool },
}

#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<ToolCall>,
}

/// Один запрос к модели.
pub fn complete(
    cfg: &ProviderConfig,
    system: &str,
    history: &[Message],
    tools: &[ToolSpec],
) -> Result<Reply, String> {
    match cfg.kind {
        ProviderKind::OpenAi => openai::complete(cfg, system, history, tools),
        ProviderKind::Anthropic => anthropic::complete(cfg, system, history, tools),
    }
}

#[derive(Clone, Debug)]
pub enum AgentEvent {
    Text(String),
    ToolStarted { name: String, input: Value },
    ToolFinished { name: String, ok: bool, output: String },
}

/// Цикл агента: спрашиваем модель, выполняем инструменты, которые она
/// попросила, отдаём результаты и повторяем, пока модель не ответит текстом.
pub fn run_agent(
    cfg: &ProviderConfig,
    system: &str,
    history: &mut Vec<Message>,
    tools: &[ToolSpec],
    max_steps: usize,
    exec: &mut dyn FnMut(&str, &Value) -> Result<String, String>,
    on_event: &mut dyn FnMut(AgentEvent),
) -> Result<(), String> {
    for _ in 0..max_steps {
        let reply = complete(cfg, system, history, tools)?;
        if !reply.text.trim().is_empty() {
            on_event(AgentEvent::Text(reply.text.clone()));
        }
        let calls = reply.calls.clone();
        history.push(Message::Assistant {
            text: reply.text,
            calls: reply.calls,
        });
        if calls.is_empty() {
            return Ok(());
        }
        for call in calls {
            on_event(AgentEvent::ToolStarted {
                name: call.name.clone(),
                input: call.input.clone(),
            });
            let (content, is_error) = match exec(&call.name, &call.input) {
                Ok(t) => (t, false),
                Err(e) => (e, true),
            };
            on_event(AgentEvent::ToolFinished {
                name: call.name.clone(),
                ok: !is_error,
                output: content.clone(),
            });
            history.push(Message::ToolResult {
                call_id: call.id,
                content,
                is_error,
            });
        }
    }
    Err("Агент сделал слишком много шагов подряд, остановил его. Можно написать «продолжай».".into())
}

pub(crate) fn post(req: ureq::Request, body: Value) -> Result<Value, String> {
    match req.timeout(Duration::from_secs(180)).send_json(body) {
        Ok(resp) => resp
            .into_json::<Value>()
            .map_err(|e| format!("Модель прислала непонятный ответ: {e}")),
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            Err(format!("Сервер модели ответил {code}: {text}"))
        }
        Err(e) => Err(format!("Не получилось достучаться до модели: {e}")),
    }
}
