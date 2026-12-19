use crate::{system_prompt, Config, Reply};
use std::sync::mpsc::Sender;
use std::time::Duration;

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

    // Refresh compact local memory before every main-agent request.
    // It supplements, but never replaces, the user's editable system prompt.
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
        let answer = body["choices"][0]["message"]["content"]
            .as_str()
            .ok_or("Provider response did not contain message content")?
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

        // Summarize after the main AI has finished so the new work is included.
        let mut completed_history = history.to_vec();
        completed_history.push(("assistant".to_string(), answer.clone()));
        let _ = crate::summarizer::update_memory(&completed_history);

        // Save a summary after the main AI completes so its latest work is included.
        let mut completed_history = history.to_vec();
        completed_history.push(("assistant".to_string(), answer.clone()));
        let _ = crate::summarizer::update_memory(&completed_history);

        return Ok((answer, total_tokens, cached_tokens));
    }

    Err("Agent reached the question limit for one request.".into())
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
    use super::parse_question_marker;

    #[test]
    fn parses_question_marker_and_options() {
        let parsed = parse_question_marker(
            "(question; Which target?; Desktop; Mobile; Web)",
        )
        .unwrap();
        assert_eq!(parsed.1, "Which target?");
        assert_eq!(parsed.2, vec!["Desktop", "Mobile", "Web"]);
    }

    #[test]
    fn preserves_text_around_question_marker() {
        let parsed = parse_question_marker(
            "Before. (question; Choose one?; A; B) After.",
        )
        .unwrap();
        assert_eq!(parsed.0, "Before. ");
        assert_eq!(parsed.3, " After.");
    }

    #[test]
    fn ignores_malformed_question_marker() {
        assert!(parse_question_marker("(question; Missing options)").is_none());
    }
}
