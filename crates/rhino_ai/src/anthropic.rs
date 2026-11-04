use serde_json::{json, Value};

use crate::{post, Message, ProviderConfig, Reply, ToolCall, ToolSpec};

pub fn complete(
    cfg: &ProviderConfig,
    system: &str,
    history: &[Message],
    tools: &[ToolSpec],
) -> Result<Reply, String> {
    let mut messages: Vec<Value> = Vec::new();
    for m in history {
        match m {
            Message::User(text) => messages.push(json!({ "role": "user", "content": text })),
            Message::Assistant { text, calls } => {
                let mut blocks = Vec::new();
                if !text.is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for c in calls {
                    blocks.push(json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": c.input }));
                }
                if blocks.is_empty() {
                    blocks.push(json!({ "type": "text", "text": "…" }));
                }
                messages.push(json!({ "role": "assistant", "content": blocks }));
            }
            Message::ToolResult {
                call_id,
                content,
                is_error,
            } => {
                let block = json!({
                    "type": "tool_result",
                    "tool_use_id": call_id,
                    "content": content,
                    "is_error": is_error,
                });
                // Anthropic ждёт все результаты одного шага в одном сообщении пользователя.
                if let Some(last) = messages.last_mut() {
                    if last["role"] == "user" {
                        if let Some(arr) = last["content"].as_array_mut() {
                            arr.push(block);
                            continue;
                        }
                    }
                }
                messages.push(json!({ "role": "user", "content": [block] }));
            }
        }
    }

    let mut body = json!({
        "model": cfg.model,
        "max_tokens": cfg.max_tokens,
        "system": system,
        "messages": messages,
    });
    if !tools.is_empty() {
        body["tools"] = tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.schema }))
            .collect::<Vec<_>>()
            .into();
    }

    let url = format!("{}/v1/messages", cfg.base_url.trim_end_matches('/'));
    let mut req = ureq::post(&url)
        .set("Content-Type", "application/json")
        .set("anthropic-version", "2023-06-01");
    if let Some(key) = cfg.key() {
        req = req.set("x-api-key", &key);
    }
    let resp = post(req, body)?;

    let blocks = resp["content"]
        .as_array()
        .ok_or_else(|| format!("В ответе нет content: {resp}"))?;
    let mut reply = Reply::default();
    for b in blocks {
        match b["type"].as_str() {
            Some("text") => reply.text.push_str(b["text"].as_str().unwrap_or("")),
            Some("tool_use") => reply.calls.push(ToolCall {
                id: b["id"].as_str().unwrap_or("").to_string(),
                name: b["name"].as_str().unwrap_or("").to_string(),
                input: b["input"].clone(),
            }),
            _ => {}
        }
    }
    Ok(reply)
}
