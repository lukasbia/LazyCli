use crate::{system_prompt, Config, Reply};
use std::sync::mpsc::Sender;
use std::time::Duration;

fn finalize_work_tool() -> serde_json::Value {\n    serde_json::json!({
    "type": "function",
    "function": {
        "name": "finalize_work",
        "description": "Finish the current task and return the final user-facing report. Call this only when the requested work is complete or you must stop because it cannot be completed. Do not call it just to pause for a normal clarification question.",
        "parameters": {
            "type": "object",
            "properties": {
                "summary": {
                    "type": "string",
                    "description": "Concise summary of what was completed or why work stopped."
                },
                "files_changed": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Repository files created, modified, or deleted. Use an empty array if none."
                },
                "tests": {
                    "type": "string",
                    "description": "Tests actually run and their exact result, or explicitly say not run."
                },
                "build": {
                    "type": "string",
                    "description": "Compilation/build actually performed and its exact result, or explicitly say not run."
                },
                "remaining_work": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Important unfinished items or blockers. Use an empty array if none."
                }
            },
            "required": ["summary", "files_changed", "tests", "build", "remaining_work"],
            "additionalProperties": false
        }
    }
});

pub(crate) fn send_chat(
    config: &Config,
    history: &[(String, String)],
    ui_tx: &Sender<Reply>,
) -> Result<(String, u64, u64), String> {
    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let system_prompt = system_prompt::load_prompt()?;
    let mut messages: Vec<serde_json::Value> = vec![serde_json::json!({
        "role": "system",
        "content": system_prompt
    })];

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
        let request_body = serde_json::json!({
            "model": config.model,
            "messages": messages,
            "tools": [finalize_work_tool()],
            "tool_choice": "auto",
            "stream": false
        });
        let response = client
            .post(&url)
            .bearer_auth(&config.api_key)
            .json(&request_body)
            .send()
            .map_err(|error| error.to_string())?;
        let status = response.status();
        let body: serde_json::Value = response
            .json()
            .map_err(|error| format!("Invalid response ({status}): {error}"))?;
        if !status.is_success() {
            return Err(body["error"]["message"]
                .as_str()
                .unwrap_or("Provider returned an error")
                .to_string());
        }

        total_tokens += body["usage"]["total_tokens"].as_u64().unwrap_or(0);
        cached_tokens += body["usage"]["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .unwrap_or(0);

        let assistant_message = &body["choices"][0]["message"];
        if let Some(tool_call) = assistant_message["tool_calls"]
            .as_array()
            .and_then(|calls| calls.iter().find(|call| {
                call["function"]["name"].as_str() == Some("finalize_work")
            }))
        {
            let report = parse_finalize_work(&tool_call["function"]["arguments"])?;
            let mut completed_history = history.to_vec();
            completed_history.push(("assistant".to_string(), report.clone()));
            let _ = crate::summarizer::update_memory(&completed_history);
            return Ok((report, total_tokens, cached_tokens));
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
            ui_tx.send(Reply::Question {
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
        return Err("Provider returned neither a message nor a finalize_work tool call.".into());
    }

    Err("Agent reached the question limit for one request.".into())
}

fn parse_finalize_work(arguments: &serde_json::Value) -> Result<String, String> {
    let parsed: serde_json::Value = if let Some(raw) = arguments.as_str() {
        serde_json::from_str(raw).map_err(|error| format!("Invalid finalize_work arguments: {error}"))?
    } else {
        arguments.clone()
    };
    let summary = parsed["summary"].as_str().unwrap_or("Work finished.");
    let files = string_array(&parsed["files_changed"]);
    let tests = parsed["tests"].as_str().unwrap_or("Not run.");
    let build = parsed["build"].as_str().unwrap_or("Not run.");
    let remaining = string_array(&parsed["remaining_work"]);

    let mut report = format!("## Work completed\n\n{summary}\n\n## Files changed\n");
    if files.is_empty() {
        report.push_str("- None reported\n");
    } else {
        for file in files {
            report.push_str(&format!("- {file}\n"));
        }
    }
    report.push_str(&format!("\n## Tests\n{tests}\n\n## Build\n{build}\n\n## Remaining work\n"));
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
    value.as_array()
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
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
    let options: Vec<String> = fields.map(str::to_string).filter(|option| !option.is_empty()).collect();
    if prompt.is_empty() || options.is_empty() {
        return None;
    }
    Some((text[..start].to_string(), prompt, options, text[end + 1..].to_string()))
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
        let parsed = parse_question_marker("(question; Which target?; Desktop; Mobile; Web)").unwrap();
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
