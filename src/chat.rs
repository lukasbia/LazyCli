use crate::{Config, Reply};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

pub(crate) fn supports_thinking(config: &Config) -> bool {
    let provider = config.provider.to_ascii_lowercase();
    let model = config.model.to_ascii_lowercase();
    if provider == "anthropic" {
        return model.contains("claude-3-7")
            || model.contains("claude-sonnet-4")
            || model.contains("claude-opus-4")
            || model.contains("claude-4");
    }
    if provider == "openai" {
        return model.starts_with("o1")
            || model.starts_with("o3")
            || model.starts_with("o4")
            || model.starts_with("gpt-5");
    }
    if provider == "xai" {
        return model.contains("grok-3-mini") || model.contains("grok-4");
    }
    if provider == "openrouter" {
        return model.contains(":thinking")
            || model.contains("deepseek-r1")
            || model.contains("/o1")
            || model.contains("/o3")
            || model.contains("/o4")
            || model.contains("claude-3-7")
            || model.contains("claude-sonnet-4");
    }
    false
}

fn reasoning_effort(config: &Config) -> &'static str {
    match config.thinking_level.as_str() {
        "low" => "low",
        "high" => "high",
        _ => "medium",
    }
}

fn provider_error(
    provider: &str,
    status: reqwest::StatusCode,
    headers: &reqwest::header::HeaderMap,
    body: &serde_json::Value,
) -> String {
    let message = body["error"]["message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .or_else(|| body["error"].as_str())
        .unwrap_or("Provider returned an error");
    let error_type = body["error"]["type"]
        .as_str()
        .or_else(|| body["error"]["code"].as_str())
        .or_else(|| body["type"].as_str());
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    let mut details = Vec::new();
    if let Some(value) = header("retry-after") {
        details.push(format!("Retry-After: {value}"));
    }
    for name in [
        "x-ratelimit-remaining-requests",
        "x-ratelimit-reset-requests",
        "x-ratelimit-remaining-tokens",
        "x-ratelimit-reset-tokens",
        "anthropic-ratelimit-requests-remaining",
        "anthropic-ratelimit-requests-reset",
        "anthropic-ratelimit-tokens-remaining",
        "anthropic-ratelimit-tokens-reset",
    ] {
        if let Some(value) = header(name) {
            details.push(format!("{name}: {value}"));
        }
    }
    let kind = error_type
        .map(|value| format!(" ({value})"))
        .unwrap_or_default();
    let extra = if details.is_empty() {
        String::new()
    } else {
        format!("\n{}", details.join(" · "))
    };
    if status.as_u16() == 429 {
        format!("{provider} HTTP 429{kind}: {message}. The provider rejected this request due to a rate or quota limit; FreeCli did not automatically retry it.{extra}")
    } else {
        format!("{provider} HTTP {status}{kind}: {message}{extra}")
    }
}

fn finalize_work_tool() -> serde_json::Value {
    serde_json::json!({
        "type": "function",
        "function": {
            "name": "finalize-work",
            "description": "Finish the current task and return the final user-facing report. Call this only when the requested work is complete or you must stop because it cannot be completed. Do not call it just to pause for a normal clarification question.",
            "parameters": {
                "type": "object",
                "properties": {
                    "summary": {"type": "string", "description": "Concise description of completed work or the blocker."},
                    "files_changed": {"type": "array", "items": {"type": "string"}, "description": "Files created, modified, or deleted."},
                    "tests": {"type": "string", "description": "Tests actually run and their result, or Not run."},
                    "build": {"type": "string", "description": "Build actually performed and its result, or Not run."},
                    "remaining_work": {"type": "array", "items": {"type": "string"}, "description": "Unfinished work or blockers."}
                },
                "required": ["summary", "files_changed", "tests", "build", "remaining_work"],
                "additionalProperties": false
            }
        }
    })
}

fn request_tool() -> serde_json::Value {
    serde_json::json!({
        "type": "function",
        "function": {
            "name": "request",
            "description": "Execute a terminal command in the selected project directory. This is the only terminal execution tool. Use it for every command, including inspection, tests, builds, and file operations. The working directory persists between calls. Inspect command output before deciding the next action.",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "Shell command to execute."}
                },
                "required": ["command"],
                "additionalProperties": false
            }
        }
    })
}

fn list_sessions_tool() -> serde_json::Value {
    serde_json::json!({
        "type": "function",
        "function": {
            "name": "list_sessions",
            "description": "List archived conversations with numbered indexes. Call this before reading an earlier conversation.",
            "parameters": {"type":"object","properties":{},"additionalProperties":false}
        }
    })
}

fn read_session_tool() -> serde_json::Value {
    serde_json::json!({
        "type": "function",
        "function": {
            "name": "read_session",
            "description": "Read an archived conversation by its 1-based index from list_sessions. Use this to retrieve context from earlier conversations.",
            "parameters": {
                "type":"object",
                "properties":{"index":{"type":"integer","minimum":1,"description":"1-based session index returned by list_sessions"}},
                "required":["index"],
                "additionalProperties":false
            }
        }
    })
}

fn anthropic_list_sessions_tool() -> serde_json::Value {
    let tool = list_sessions_tool()["function"].clone();
    serde_json::json!({"name":tool["name"],"description":tool["description"],"input_schema":tool["parameters"]})
}

fn anthropic_read_session_tool() -> serde_json::Value {
    let tool = read_session_tool()["function"].clone();
    serde_json::json!({"name":tool["name"],"description":tool["description"],"input_schema":tool["parameters"]})
}

fn computer_tool() -> serde_json::Value {
    serde_json::json!({
        "type": "function",
        "function": {
            "name": "computer",
            "description": "Interact with the user's actual desktop. Use screenshot first to inspect the screen. Actions: screenshot; click with x,y and optional button left/right/middle; move with x,y; scroll with amount and optional axis vertical/horizontal; type with text; key with a named key such as Enter, Escape, Tab, Ctrl, Shift, Alt, arrows, or F1-F12. Coordinates are screen pixels from the top-left. After important actions, take another screenshot and inspect the result. Do not use this tool to execute terminal commands.",
            "parameters": {
                "type": "object",
                "properties": {
                    "action": {"type":"string","enum":["screenshot","click","move","scroll","type","key"]},
                    "x": {"type":"integer"},
                    "y": {"type":"integer"},
                    "button": {"type":"string","enum":["left","right","middle"]},
                    "amount": {"type":"integer"},
                    "axis": {"type":"string","enum":["vertical","horizontal"]},
                    "text": {"type":"string"},
                    "key": {"type":"string"}
                },
                "required": ["action"],
                "additionalProperties": false
            }
        }
    })
}

fn anthropic_computer_tool() -> serde_json::Value {
    let tool = computer_tool()["function"].clone();
    serde_json::json!({
        "name": tool["name"],
        "description": tool["description"],
        "input_schema": tool["parameters"]
    })
}

fn execute_computer(arguments: &serde_json::Value) -> crate::computer::ComputerResult {
    let parsed = if let Some(raw) = arguments.as_str() {
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(value) => value,
            Err(error) => {
                return crate::computer::ComputerResult {
                    text: format!("computer error: invalid arguments: {error}"),
                    screenshot_base64: None,
                }
            }
        }
    } else {
        arguments.clone()
    };
    match crate::computer::execute(&parsed) {
        Ok(result) => result,
        Err(error) => crate::computer::ComputerResult {
            text: format!("computer error: {error}"),
            screenshot_base64: None,
        },
    }
}

fn openai_tool_result(name: &str, result: crate::computer::ComputerResult) -> serde_json::Value {
    if name != "computer" {
        return serde_json::Value::String(result.text);
    }
    let mut content = vec![serde_json::json!({"type":"text","text":result.text})];
    if let Some(image) = result.screenshot_base64 {
        content.push(serde_json::json!({
            "type":"image_url",
            "image_url":{"url":format!("data:image/png;base64,{image}")}
        }));
    }
    serde_json::Value::Array(content)
}

fn anthropic_tool_result(name: &str, result: crate::computer::ComputerResult) -> serde_json::Value {
    if name != "computer" {
        return serde_json::Value::String(result.text);
    }
    let mut content = vec![serde_json::json!({"type":"text","text":result.text})];
    if let Some(image) = result.screenshot_base64 {
        content.push(serde_json::json!({
            "type":"image",
            "source":{"type":"base64","media_type":"image/png","data":image}
        }));
    }
    serde_json::Value::Array(content)
}

fn anthropic_request_tool() -> serde_json::Value {
    let tool = request_tool()["function"].clone();
    serde_json::json!({
        "name": tool["name"],
        "description": tool["description"],
        "input_schema": tool["parameters"]
    })
}

fn execute_request(arguments: &serde_json::Value, working_directory: &mut PathBuf) -> String {
    let parsed = if let Some(raw) = arguments.as_str() {
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(value) => value,
            Err(error) => return format!("request error: invalid arguments: {error}"),
        }
    } else {
        arguments.clone()
    };
    let Some(command) = parsed["command"].as_str() else {
        return "request error: the command field is required".into();
    };
    match crate::terminal::request(command, working_directory) {
        Ok(result) => result.into_text(),
        Err(error) => format!("request error: {error}"),
    }
}

pub(crate) fn send_chat(
    config: &Config,
    history: &[(String, String)],
    ui_tx: &Sender<Reply>,
    working_directory: Option<PathBuf>,
) -> Result<(String, u64, u64), String> {
    let mut terminal_cwd = working_directory
        .or_else(|| std::env::current_dir().ok())
        .ok_or_else(|| "Could not determine the terminal working directory".to_string())?;
    if config.provider == "Anthropic" {
        return send_anthropic_chat(config, history, ui_tx, terminal_cwd);
    }
    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let system_prompt = include_str!("../systemprompt.md").trim();
    let mut messages: Vec<serde_json::Value> = vec![
        serde_json::json!({"role":"system","content":system_prompt}),
        serde_json::json!({"role":"system","content":"Session archive: You can call list_sessions to discover saved conversations, then read_session with a returned 1-based index to inspect one. Use these tools when the user refers to an earlier conversation, asks what was decided before, or asks you to continue previous work. Do not claim to remember a session you have not read. Read only the relevant sessions."}),
    ];

    if let Ok(memory) = crate::summarizer::load_memory() {
        if !memory.trim().is_empty() {
            messages.push(serde_json::json!({
                "role": "system",
                "content": format!("Project and work context memory (summarized locally):\n{memory}")
            }));
        }
    }
    messages.extend(
        history
            .iter()
            .map(|(role, content)| serde_json::json!({"role": role, "content": content})),
    );

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|error| error.to_string())?;
    let mut total_tokens = 0u64;
    let mut cached_tokens = 0u64;

    for _ in 0..8 {
        let mut request_body = serde_json::json!({
            "model": config.model,
            "messages": messages,
            "tools": [request_tool(), computer_tool(), list_sessions_tool(), read_session_tool(), finalize_work_tool()],
            "tool_choice": "auto",
            "stream": false
        });
        if supports_thinking(config) {
            request_body["reasoning_effort"] = serde_json::json!(reasoning_effort(config));
        }
        let response = client
            .post(&url)
            .bearer_auth(&config.api_key)
            .json(&request_body)
            .send()
            .map_err(|error| error.to_string())?;
        let status = response.status();
        let headers = response.headers().clone();
        let body: serde_json::Value = response
            .json()
            .map_err(|error| format!("Invalid {} response ({status}): {error}", config.provider))?;
        if !status.is_success() {
            return Err(provider_error(&config.provider, status, &headers, &body));
        }

        total_tokens += body["usage"]["total_tokens"].as_u64().unwrap_or(0);
        cached_tokens += body["usage"]["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .unwrap_or(0);

        let assistant_message = &body["choices"][0]["message"];
        if let Some(tool_calls) = assistant_message["tool_calls"]
            .as_array()
            .filter(|calls| !calls.is_empty())
        {
            messages.push(serde_json::json!({"role": "assistant", "content": assistant_message["content"], "tool_calls": tool_calls}));
            for call in tool_calls {
                let name = call["function"]["name"].as_str().unwrap_or_default();
                let arguments = &call["function"]["arguments"];
                if name == "finalize-work" {
                    let report = parse_finalize_work(arguments)?;
                    let mut completed_history = history.to_vec();
                    completed_history.push(("assistant".to_string(), report.clone()));
                    let _ = crate::summarizer::update_memory(&completed_history);
                    return Ok((report, total_tokens, cached_tokens));
                }
                let result = if name == "request" {
                    crate::computer::ComputerResult {
                        text: execute_request(arguments, &mut terminal_cwd),
                        screenshot_base64: None,
                    }
                } else if name == "computer" {
                    execute_computer(arguments)
                } else if name == "list_sessions" {
                    crate::computer::ComputerResult {
                        text: crate::sessions::sessions_for_agent(),
                        screenshot_base64: None,
                    }
                } else if name == "read_session" {
                    let index = arguments["index"].as_u64().unwrap_or(0) as usize;
                    crate::computer::ComputerResult {
                        text: crate::sessions::read_session_for_agent(index)
                            .unwrap_or_else(|error| error),
                        screenshot_base64: None,
                    }
                } else {
                    crate::computer::ComputerResult {
                        text: format!("Unsupported tool: {name}"),
                        screenshot_base64: None,
                    }
                };
                messages.push(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": call["id"],
                    "content": openai_tool_result(name, result)
                }));
            }
            continue;
        }

        let answer = assistant_message["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        if let Some((before, prompt, options, after)) = parse_question_marker(&answer) {
            if !before.trim().is_empty() {
                messages.push(serde_json::json!({"role": "assistant", "content": before.trim()}));
            }
            let (answer_tx, answer_rx) = std::sync::mpsc::channel();
            ui_tx
                .send(Reply::Question {
                    prompt: prompt.clone(),
                    options: options.clone(),
                    answer_tx,
                })
                .map_err(|_| "Could not display the agent question".to_string())?;
            let user_answer = answer_rx
                .recv()
                .map_err(|_| "Question response was cancelled".to_string())?;
            messages.push(serde_json::json!({
                "role": "assistant",
                "content": format!("Question: {}\nOptions: {}", prompt, options.join(" | "))
            }));
            messages.push(serde_json::json!({"role": "user", "content": user_answer}));
            if !after.trim().is_empty() {
                messages.push(serde_json::json!({"role": "assistant", "content": after.trim()}));
            }
            continue;
        }

        // Older or non-tool-capable providers may return a normal assistant message.
        if !answer.trim().is_empty() {
            let mut completed_history = history.to_vec();
            completed_history.push(("assistant".to_string(), answer.clone()));
            let _ = crate::summarizer::update_memory(&completed_history);
            return Ok((answer, total_tokens, cached_tokens));
        }
        return Err("Provider returned neither a message nor a finalize-work tool call.".into());
    }

    Err("Agent reached the question limit for one request.".into())
}

fn parse_finalize_work(arguments: &serde_json::Value) -> Result<String, String> {
    let parsed: serde_json::Value = if let Some(raw) = arguments.as_str() {
        serde_json::from_str(raw)
            .map_err(|error| format!("Invalid finalize_work arguments: {error}"))?
    } else {
        arguments.clone()
    };
    let summary = parsed["summary"].as_str().unwrap_or("Work finished.");
    let files = string_array(&parsed["files_changed"]);
    let tests = parsed["tests"].as_str().unwrap_or("Not run.");
    let build = parsed["build"].as_str().unwrap_or("Not run.");
    let remaining = string_array(&parsed["remaining_work"]);

    let mut report =
        format!("lazyagent^~^;\n\n## Work completed\n\n{summary}\n\n## Files changed\n");
    if files.is_empty() {
        report.push_str("- None reported\n");
    } else {
        for file in files {
            report.push_str(&format!("- {file}\n"));
        }
    }
    report.push_str(&format!(
        "\n## Tests\n{tests}\n\n## Build\n{build}\n\n## Remaining work\n"
    ));
    if remaining.is_empty() {
        report.push_str("- None reported\n");
    } else {
        for item in remaining {
            report.push_str(&format!("- {item}\n"));
        }
    }
    Ok(report)
}

fn string_array(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Parse the special assistant-response marker:
/// (question; question text; option one; option two)
fn parse_question_marker(text: &str) -> Option<(String, String, Vec<String>, String)> {
    let start = text.find("(question;")?;
    let end = text[start..].find(')')? + start;
    let marker = &text[start + 1..end];
    let mut fields = marker.split(';').map(str::trim);
    if fields.next()? != "question" {
        return None;
    }
    let prompt = fields.next()?.to_string();
    let options: Vec<String> = fields
        .map(str::to_string)
        .filter(|option| !option.is_empty())
        .collect();
    if prompt.is_empty() || options.is_empty() {
        return None;
    }
    Some((
        text[..start].to_string(),
        prompt,
        options,
        text[end + 1..].to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::{parse_finalize_work, parse_question_marker};

    #[test]
    fn finalize_work_formats_a_complete_report() {
        let args = serde_json::json!({
            "summary": "Implemented the feature.",
            "files_changed": ["src/chat.rs", "systemprompt.md"],
            "tests": "cargo test passed.",
            "build": "cargo build passed.",
            "remaining_work": []
        });
        let report = parse_finalize_work(&args).unwrap();
        assert!(report.contains("Implemented the feature."));
        assert!(report.contains("- src/chat.rs"));
        assert!(report.contains("cargo test passed."));
        assert!(report.contains("- None reported"));
    }

    #[test]
    fn finalize_work_accepts_json_encoded_arguments() {
        let args = serde_json::Value::String(
            r#"{"summary":"Done","files_changed":[],"tests":"Not run","build":"Not run","remaining_work":["CI pending"]}"#.into()
        );
        let report = parse_finalize_work(&args).unwrap();
        assert!(report.contains("CI pending"));
    }

    #[test]
    fn parses_question_marker_and_options() {
        let parsed =
            parse_question_marker("(question; Which target?; Desktop; Mobile; Web)").unwrap();
        assert_eq!(parsed.1, "Which target?");
        assert_eq!(parsed.2, vec!["Desktop", "Mobile", "Web"]);
    }

    #[test]
    fn preserves_text_around_question_marker() {
        let parsed = parse_question_marker("Before. (question; Choose one?; A; B) After.").unwrap();
        assert_eq!(parsed.0, "Before. ");
        assert_eq!(parsed.3, " After.");
    }

    #[test]
    fn ignores_malformed_question_marker() {
        assert!(parse_question_marker("(question; Missing options)").is_none());
    }
}

fn anthropic_finalize_tool() -> serde_json::Value {
    let tool = finalize_work_tool()["function"].clone();
    serde_json::json!({"name":tool["name"],"description":tool["description"],"input_schema":tool["parameters"]})
}
fn send_anthropic_chat(
    config: &Config,
    history: &[(String, String)],
    ui_tx: &Sender<Reply>,
    mut terminal_cwd: PathBuf,
) -> Result<(String, u64, u64), String> {
    let url = format!("{}/messages", config.base_url.trim_end_matches('/'));
    let system = format!("{}\n\nSession archive: You can call list_sessions to discover saved conversations, then read_session with a returned 1-based index to inspect one. Use these tools when the user refers to an earlier conversation, asks what was decided before, or asks you to continue previous work. Do not claim to remember a session you have not read. Read only the relevant sessions.", include_str!("../systemprompt.md").trim());
    let mut messages: Vec<serde_json::Value> = Vec::new();
    if let Ok(memory) = crate::summarizer::load_memory() {
        if !memory.trim().is_empty() {
            messages.push(serde_json::json!({"role":"user","content":format!("Project context memory:\n{memory}")}));
            messages.push(serde_json::json!({"role":"assistant","content":"I will use this project context where relevant."}));
        }
    }
    for (role, content) in history {
        if role == "user" || role == "assistant" {
            messages.push(serde_json::json!({"role":role,"content":content}));
        }
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;
    let mut total_tokens = 0u64;
    let mut cached_tokens = 0u64;
    for _ in 0..8 {
        let mut request_body = serde_json::json!({"model":config.model,"max_tokens":8192,"system":system,"messages":messages,"tools":[anthropic_request_tool(),anthropic_computer_tool(),anthropic_list_sessions_tool(),anthropic_read_session_tool(),anthropic_finalize_tool()]});
        if supports_thinking(config) {
            let budget_tokens = match config.thinking_level.as_str() {
                "low" => 2048,
                "high" => 6144,
                _ => 4096,
            };
            request_body["thinking"] =
                serde_json::json!({"type":"enabled","budget_tokens":budget_tokens});
        }
        let response = client
            .post(&url)
            .header("x-api-key", &config.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&request_body)
            .send()
            .map_err(|e| format!("Anthropic request failed: {e}"))?;
        let status = response.status();
        let headers = response.headers().clone();
        let body: serde_json::Value = response
            .json()
            .map_err(|e| format!("Invalid Anthropic response ({status}): {e}"))?;
        if !status.is_success() {
            return Err(provider_error("Anthropic", status, &headers, &body));
        }
        total_tokens += body["usage"]["input_tokens"].as_u64().unwrap_or(0)
            + body["usage"]["output_tokens"].as_u64().unwrap_or(0);
        cached_tokens += body["usage"]["cache_read_input_tokens"]
            .as_u64()
            .unwrap_or(0);
        let blocks = body["content"].as_array().cloned().unwrap_or_default();
        let tool_uses = blocks
            .iter()
            .filter(|block| block["type"].as_str() == Some("tool_use"))
            .collect::<Vec<_>>();
        if !tool_uses.is_empty() {
            if let Some(tool) = tool_uses
                .iter()
                .find(|tool| tool["name"].as_str() == Some("finalize-work"))
            {
                let report = parse_finalize_work(&tool["input"])?;
                let mut completed = history.to_vec();
                completed.push(("assistant".into(), report.clone()));
                let _ = crate::summarizer::update_memory(&completed);
                return Ok((report, total_tokens, cached_tokens));
            }
            messages.push(serde_json::json!({"role":"assistant","content":blocks.clone()}));
            let mut results = Vec::new();
            for tool in tool_uses {
                let name = tool["name"].as_str().unwrap_or_default();
                let result = if name == "request" {
                    crate::computer::ComputerResult {
                        text: execute_request(&tool["input"], &mut terminal_cwd),
                        screenshot_base64: None,
                    }
                } else if name == "computer" {
                    execute_computer(&tool["input"])
                } else if name == "list_sessions" {
                    crate::computer::ComputerResult {
                        text: crate::sessions::sessions_for_agent(),
                        screenshot_base64: None,
                    }
                } else if name == "read_session" {
                    let index = tool["input"]["index"].as_u64().unwrap_or(0) as usize;
                    crate::computer::ComputerResult {
                        text: crate::sessions::read_session_for_agent(index)
                            .unwrap_or_else(|error| error),
                        screenshot_base64: None,
                    }
                } else {
                    crate::computer::ComputerResult {
                        text: format!("Unsupported tool: {name}"),
                        screenshot_base64: None,
                    }
                };
                results.push(serde_json::json!({"type":"tool_result","tool_use_id":tool["id"],"content":anthropic_tool_result(name, result)}));
            }
            messages.push(serde_json::json!({"role":"user","content":results}));
            continue;
        }
        let answer = blocks
            .iter()
            .filter(|b| b["type"].as_str() == Some("text"))
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if let Some((before, prompt, options, after)) = parse_question_marker(&answer) {
            if !before.trim().is_empty() {
                messages.push(serde_json::json!({"role":"assistant","content":before.trim()}));
            }
            let (answer_tx, answer_rx) = std::sync::mpsc::channel();
            ui_tx
                .send(Reply::Question {
                    prompt: prompt.clone(),
                    options: options.clone(),
                    answer_tx,
                })
                .map_err(|_| "Could not display the agent question".to_string())?;
            let user_answer = answer_rx
                .recv()
                .map_err(|_| "Question response was cancelled".to_string())?;
            messages.push(serde_json::json!({"role":"assistant","content":format!("Question: {prompt}\nOptions: {}",options.join(" | "))}));
            messages.push(serde_json::json!({"role":"user","content":user_answer}));
            if !after.trim().is_empty() {
                messages.push(serde_json::json!({"role":"assistant","content":after.trim()}));
            }
            continue;
        }
        if !answer.trim().is_empty() {
            let mut completed = history.to_vec();
            completed.push(("assistant".into(), answer.clone()));
            let _ = crate::summarizer::update_memory(&completed);
            return Ok((answer, total_tokens, cached_tokens));
        }
        return Err("Anthropic returned neither text nor a finalize_work tool call.".into());
    }
    Err("Agent reached the question limit for one request.".into())
}
