use crate::{Config, ModelInfo};
use std::time::Duration;

pub(crate) fn fetch_provider_models(provider: &str, base_url: &str, api_key: &str) -> Result<Vec<ModelInfo>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build().map_err(|e| e.to_string())?;

    if provider == "Anthropic" {
        let response = client.get(format!("{}/models", base_url.trim_end_matches('/')))
            .header("x-api-key", api_key).header("anthropic-version", "2023-06-01")
            .send().map_err(|e| format!("Anthropic model-list request failed: {e}"))?;
        let status = response.status();
        let body: serde_json::Value = response.json().map_err(|e| format!("Invalid Anthropic model-list response ({status}): {e}"))?;
        if !status.is_success() { return Err(body["error"]["message"].as_str().unwrap_or("Anthropic model-list request failed").to_string()); }
        let data = body["data"].as_array().ok_or("Anthropic model list did not contain a data array")?;
        let mut models = data.iter().filter_map(|item| {
            let id = item["id"].as_str()?;
            Some(ModelInfo { id: id.to_string(), name: item["display_name"].as_str().unwrap_or(id).to_string(), reasoning: id.contains("opus") || id.contains("sonnet"), coding: true, text_only: true, free: false })
        }).collect::<Vec<_>>();
        models.sort_by(|a,b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        return Ok(models);
    }
    if provider == "Perplexity" {
        return Ok(perplexity_models());
    }

    let (url, google_key_auth) = match provider {
        "OpenCode" => ("https://opencode.ai/inference/v1/models".to_string(), false),
        "Google Gemini" => ("https://generativelanguage.googleapis.com/v1beta/models".to_string(), true),
        _ => (format!("{}/models", base_url.trim_end_matches('/')), false),
    };

    let mut request = client.get(&url);
    if google_key_auth {
        request = request.header("x-goog-api-key", api_key);
    } else {
        request = request.bearer_auth(api_key);
    }
    let response = request.send().map_err(|e| format!("{provider} model-list request failed: {e}"))?;
    let status = response.status();
    let body: serde_json::Value = response.json()
        .map_err(|e| format!("Invalid {provider} model-list response ({status}): {e}"))?;
    if !status.is_success() {
        let message = body["error"]["message"].as_str()
            .or_else(|| body["message"].as_str())
            .unwrap_or("provider rejected the model-list request");
        return Err(format!("{provider} HTTP {status}: {message}"));
    }
    parse_provider_models(provider, &body)
}

pub(crate) fn parse_provider_models(provider: &str, body: &serde_json::Value) -> Result<Vec<ModelInfo>, String> {
    let data = body["data"].as_array()
        .or_else(|| body["models"].as_array())
        .ok_or_else(|| format!("{provider} model list did not contain a data/models array"))?;
    let mut models = Vec::new();
    for item in data {
        let raw_id = item["id"].as_str()
            .or_else(|| item["name"].as_str());
        let Some(raw_id) = raw_id else { continue };
        let id = raw_id.strip_prefix("models/").unwrap_or(raw_id);
        if id.trim().is_empty() || !is_chat_model(provider, id, item) { continue; }
        let name = item["name"].as_str()
            .filter(|name| !name.starts_with("models/"))
            .unwrap_or(id);
        let pricing = &item["pricing"];
        let prompt_free = pricing["prompt"].as_str().is_some_and(|v| v.parse::<f64>().unwrap_or(1.0) == 0.0)
            || pricing["prompt"].as_f64().is_some_and(|v| v == 0.0);
        let completion_free = pricing["completion"].as_str().is_some_and(|v| v.parse::<f64>().unwrap_or(1.0) == 0.0)
            || pricing["completion"].as_f64().is_some_and(|v| v == 0.0);
        let free = id == "openrouter/free"
            || id.ends_with(":free")
            || item["free"].as_bool() == Some(true)
            || (prompt_free && completion_free)
            || (provider == "Together AI" && combined_model_is_free(id, name))
            || (provider == "Google Gemini" && gemini_free_model(id))
            || provider == "Groq";
        let combined = format!("{} {}", id, name).to_ascii_lowercase();
        let reasoning = item["reasoning"].as_bool() == Some(true)
            || item["supported_parameters"].as_array().is_some_and(|values| values.iter().any(|v| v.as_str() == Some("reasoning")))
            || ["reason", "thinking", "think", "deepseek-r", "qwq", " o1", "o3-", "o4-"].iter().any(|word| combined.contains(word));
        let coding = ["code", "coder", "codex", "devstral", "starcoder", "codestral"].iter().any(|word| combined.contains(word))
            || combined.contains("gpt-")
            || combined.contains("codellama")
            || (provider == "DeepSeek" && !combined.contains("vl"));
        let text_only = is_text_only(item);
        models.push(ModelInfo {
            id: id.to_string(), name: name.to_string(), reasoning, coding, text_only, free,
        });
    }
    models.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    models.dedup_by(|a, b| a.id == b.id);
    Ok(models)
}

pub(crate) fn combined_model_is_free(id: &str, name: &str) -> bool {
    format!("{id} {name}").to_ascii_lowercase().contains("free")
}

pub(crate) fn gemini_free_model(id: &str) -> bool {
    matches!(id,
        "gemini-4-hydrogen"
        | "gemini-3.8-flash"
        | "gemini-3.6-flash"
        | "gemini-3.5-flash-lite"
        | "gemini-3.1-flash-lite"
        | "gemini-2.5-flash-lite"
    )
}

pub(crate) fn is_chat_model(provider: &str, id: &str, item: &serde_json::Value) -> bool {
    if provider == "OpenCode" {
        return item["api"].as_object().is_some_and(|api| api.contains_key("chat-completions"));
    }
    if provider == "Mistral" {
        return item["job"].as_str().is_none_or(|job| job == "chat");
    }
    if provider == "Google Gemini" {
        let lower = id.to_ascii_lowercase();
        return (lower.starts_with("gemini-") || lower.starts_with("models/gemini-"))
            && !["embedding", "tts", "image", "aqa"].iter().any(|part| lower.contains(part));
    }
    if provider == "DeepSeek" {
        return item["api"].as_object().is_none_or(|api| api.contains_key("chat-completions"));
    }
    if provider == "OpenRouter" {
        return item["architecture"]["modality"].as_str().is_none_or(|m| m.contains("->text"))
            && !id.contains("embed") && !id.contains("rerank") && !id.contains("moderation");
    }
    let lower = id.to_ascii_lowercase();
    !["embed", "rerank", "whisper", "transcribe", "speech", "tts", "audio", "image", "moderation", "guard", "safety"]
        .iter().any(|part| lower.contains(part))
}

pub(crate) fn is_text_only(item: &serde_json::Value) -> bool {
    let input = item["architecture"]["input_modalities"].as_array()
        .or_else(|| item["input_modalities"].as_array());
    let output = item["architecture"]["output_modalities"].as_array()
        .or_else(|| item["output_modalities"].as_array());
    match (input, output) {
        (Some(input), Some(output)) => input.iter().all(|v| v.as_str() == Some("text"))
            && output.iter().all(|v| v.as_str() == Some("text")),
        _ => false,
    }
}

pub(crate) fn perplexity_models() -> Vec<ModelInfo> {
    ["sonar", "sonar-pro", "sonar-reasoning", "sonar-reasoning-pro", "sonar-deep-research"]
        .iter().map(|id| ModelInfo {
            id: (*id).to_string(), name: (*id).to_string(),
            reasoning: id.contains("reasoning"), coding: false, text_only: true, free: false,
        }).collect()
}

pub(crate) fn parse_opencode_models(body: &serde_json::Value) -> Result<Vec<ModelInfo>, String> {
    parse_provider_models("OpenCode", body)
}
