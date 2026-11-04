use serde_json::{json, Value};

use crate::{post, Message, ProviderConfig, Reply, ToolCall, ToolSpec};

pub fn complete(
    cfg: &ProviderConfig,
    system: &str,
    history: &[Message],
    tools: &[ToolSpec],
) -> Result<Reply, String> {
    let mut messages = vec![json!({ "role": "system", "content": system })];
    for m in history {
        match m {
            Message::User(text) => messages.push(json!({ "role": "user", "content": text })),
            Message::Assistant { text, calls } => {
                let content = if text.is_empty() { Value::Null } else { json!(text) };
                let mut msg = json!({ "role": "assistant", "content": content });
                if !calls.is_empty() {
                    msg["tool_calls"] = calls
                        .iter()
                        .map(|c| {
                            json!({
                                "id": c.id,
                                "type": "function",
                                "function": { "name": c.name, "arguments": c.input.to_string() }
                            })
                        })
                        .collect::<Vec<_>>()
                        .into();
                }
                messages.push(msg);
            }
            Message::ToolResult { call_id, content, .. } => messages.push(json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": content,
            })),
        }
    }

    let mut body = json!({ "model": cfg.model, "messages": messages, "max_tokens": cfg.max_tokens });
    if !tools.is_empty() {
        body["tools"] = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": { "name": t.name, "description": t.description, "parameters": t.schema }
                })
            })
            .collect::<Vec<_>>()
            .into();
    }

    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let mut req = ureq::post(&url).set("Content-Type", "application/json");
    if let Some(key) = cfg.key() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let resp = post(req, body)?;

    let msg = &resp["choices"][0]["message"];
    if msg.is_null() {
        return Err(format!("В ответе нет сообщения: {resp}"));
    }
    let text = msg["content"].as_str().unwrap_or("").to_string();
    let calls = msg["tool_calls"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|c| ToolCall {
                    id: c["id"].as_str().unwrap_or("").to_string(),
                    name: c["function"]["name"].as_str().unwrap_or("").to_string(),
                    // Аргументы приходят строкой с JSON внутри.
                    input: c["function"]["arguments"]
                        .as_str()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or_else(|| json!({})),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Reply { text, calls })
}
