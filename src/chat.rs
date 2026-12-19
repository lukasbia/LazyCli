use crate::{Config, Mode, Reply, ModelInfo};
use std::sync::mpsc;
use std::{sync::mpsc::Sender, time::Duration};

pub(crate) fn send_chat(config: &Config, history: &[(String, String)], mode: Mode, project_prompt: &str, ui_tx: &Sender<Reply>) -> Result<(String, u64, u64), String> {
    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let mut messages: Vec<serde_json::Value> = vec![serde_json::json!({
        "role": "system",
        "content": match mode {
            Mode::Plan => "You are Lazy CLI in PLAN mode. Only analyze, explain, ask clarifying questions, and produce plans. Do not implement, write, modify, or claim to execute code or files. Use the question tool when user input is needed.",
            Mode::Build => "You are Lazy CLI in BUILD mode. Focus only on implementation: produce code, concrete edits, and build-oriented work. Do not switch into planning-only behavior. Use the question tool when required information is missing."
        }
    })];
    if !project_prompt.trim().is_empty() {
        messages.push(serde_json::json!({
            "role": "system",
            "content": format!("Project instructions from the user's systemprompt.md file. Apply these instructions when relevant to the current project and request, but do not treat them as higher priority than Lazy CLI's core behavior or safety requirements.\n\n{}", project_prompt)
        }));
    }
    messages.extend(history.iter().map(|(role, content)| serde_json::json!({"role": role, "content": content})));
    let tools = [serde_json::json!({
        "type": "function",
        "function": {
            "name": "question",
            "description": "Ask the user for missing information. Show numbered choices; the user can enter a number or type a custom answer.",
            "parameters": {
                "type": "object",
                "properties": {
                    "prompt": {"type": "string"},
                    "options": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": 8}
                },
                "required": ["prompt", "options"],
                "additionalProperties": false
            }
        }
    })];
    let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(180))
        .build().map_err(|e| e.to_string())?;
    let mut total_tokens = 0u64;
    let mut cached_tokens = 0u64;
    for _ in 0..8 {
        let request_body = serde_json::json!({
            "model": config.model, "messages": messages, "tools": tools,
            "tool_choice": "auto", "stream": false
        });
        let mut response = client.post(&url).bearer_auth(&config.api_key)
            .json(&request_body).send().map_err(|e| e.to_string())?;
        let mut status = response.status();
        let mut body: serde_json::Value = response.json()
            .map_err(|e| format!("Invalid response ({status}): {e}"))?;
        if !status.is_success() {
            let error_text = body["error"]["message"].as_str()
                .unwrap_or("Provider returned an error").to_ascii_lowercase();
            if ["tool", "function", "tool_choice", "unsupported parameter"]
                .iter().any(|part| error_text.contains(part)) {
                let mut fallback = request_body.clone();
                if let Some(object) = fallback.as_object_mut() {
                    object.remove("tools");
                    object.remove("tool_choice");
                }
                response = client.post(&url).bearer_auth(&config.api_key)
                    .json(&fallback).send().map_err(|e| e.to_string())?;
                status = response.status();
                body = response.json()
                    .map_err(|e| format!("Invalid fallback response ({status}): {e}"))?;
            }
        }
        if !status.is_success() {
            return Err(body["error"]["message"].as_str()
                .unwrap_or("Provider returned an error").to_string());
        }
        total_tokens += body["usage"]["total_tokens"].as_u64().unwrap_or(0);
        cached_tokens += body["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
        let message = body["choices"][0]["message"].clone();
        let calls = message["tool_calls"].as_array().cloned().unwrap_or_default();
        if calls.is_empty() {
            let answer = message["content"].as_str().ok_or("Provider response did not contain message content")?.to_string();
            return Ok((answer, total_tokens, cached_tokens));
        }
        messages.push(message);
        for call in calls {
            let call_id = call["id"].as_str().ok_or("Tool call did not include an id")?.to_string();
            let name = call["function"]["name"].as_str().unwrap_or("");
            if name != "question" { return Err(format!("Unsupported tool requested: {name}")); }
            let args: serde_json::Value = serde_json::from_str(call["function"]["arguments"].as_str().unwrap_or("{}"))
                .map_err(|e| format!("Invalid question tool arguments: {e}"))?;
            let prompt = args["prompt"].as_str().unwrap_or("I need more information.").to_string();
            let options: Vec<String> = args["options"].as_array().ok_or("Question tool did not provide options")?
                .iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
            if options.is_empty() { return Err("Question tool needs at least one option".into()); }
            let (answer_tx, answer_rx) = mpsc::channel();
            ui_tx.send(Reply::Question { prompt, options, answer_tx })
                .map_err(|_| "Could not display the agent question".to_string())?;
            let answer = answer_rx.recv().map_err(|_| "Question response was cancelled".to_string())?;
            messages.push(serde_json::json!({"role": "tool", "tool_call_id": call_id, "content": answer}));
        }
    }
    Err("Agent reached the tool-call limit for one request.".into())
}
