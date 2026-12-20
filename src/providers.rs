use crate::ModelInfo;
use std::time::Duration;

pub(crate) fn fetch_provider_models(
    provider: &str,
    base_url: &str,
    api_key: &str,
) -> Result<Vec<ModelInfo>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    if provider == "Anthropic" {
        // Anthropic paginates /models. Walk every page so the picker is not
        // limited to the first page (and never filter by whether a model is paid).
        let endpoint = format!("{}/models", base_url.trim_end_matches('/'));
        let mut after_id: Option<String> = None;
        let mut items = Vec::new();
        loop {
            let mut request = client
                .get(&endpoint)
                .query(&[("limit", "1000")])
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01");
            if let Some(cursor) = after_id.as_deref() {
                request = request.query(&[("after_id", cursor)]);
            }
            let response = request
                .send()
                .map_err(|e| format!("Anthropic model-list request failed: {e}"))?;
            let status = response.status();
            let body: serde_json::Value = response
                .json()
                .map_err(|e| format!("Invalid Anthropic model-list response ({status}): {e}"))?;
            if !status.is_success() {
                return Err(body["error"]["message"]
                    .as_str()
                    .unwrap_or("Anthropic model-list request failed")
                    .to_string());
            }
            let page = body["data"]
                .as_array()
                .ok_or("Anthropic model list did not contain a data array")?;
            if page.is_empty() {
                break;
            }
            let last_id = page
                .last()
                .and_then(|item| item["id"].as_str())
                .map(str::to_owned);
            items.extend(page.iter().cloned());
            if body["has_more"].as_bool() != Some(true) {
                break;
            }
            let Some(cursor) = body["last_id"].as_str().map(str::to_owned).or(last_id) else {
                break;
            };
            if after_id.as_deref() == Some(cursor.as_str()) {
                break;
            }
            after_id = Some(cursor);
        }
        let mut models = items
            .iter()
            .filter_map(|item| {
                let id = item["id"].as_str()?;
                Some(ModelInfo {
                    id: id.to_string(),
                    name: item["display_name"].as_str().unwrap_or(id).to_string(),
                    reasoning: id.contains("opus") || id.contains("sonnet"),
                    coding: true,
                    text_only: true,
                    free: false,
                })
            })
            .collect::<Vec<_>>();
        models.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        models.dedup_by(|a, b| a.id == b.id);
        return Ok(models);
    }
    if provider == "Perplexity" {
        return Ok(perplexity_models());
    }

    let (url, google_key_auth) = match provider {
        "OpenCode" => ("https://opencode.ai/inference/v1/models".to_string(), false),
        "Google Gemini" => (
            "https://generativelanguage.googleapis.com/v1beta/models".to_string(),
            true,
        ),
        _ => (format!("{}/models", base_url.trim_end_matches('/')), false),
    };

    // Gemini's model catalog is paginated with nextPageToken. Fetch every
    // page and retain every generateContent-capable model, including free-tier
    // models; price is metadata, never a visibility filter.
    if google_key_auth {
        let mut page_token: Option<String> = None;
        let mut all_models = Vec::new();
        loop {
            let mut request = client
                .get(&url)
                .query(&[("pageSize", "1000")])
                .header("x-goog-api-key", api_key);
            if let Some(token) = page_token.as_deref() {
                request = request.query(&[("pageToken", token)]);
            }
            let response = request
                .send()
                .map_err(|e| format!("{provider} model-list request failed: {e}"))?;
            let status = response.status();
            let body: serde_json::Value = response
                .json()
                .map_err(|e| format!("Invalid {provider} model-list response ({status}): {e}"))?;
            if !status.is_success() {
                let message = body["error"]["message"]
                    .as_str()
                    .unwrap_or("provider rejected the model-list request");
                return Err(format!("{provider} HTTP {status}: {message}"));
            }
            if let Some(page) = body["models"].as_array() {
                all_models.extend(page.iter().cloned());
            }
            let Some(next) = body["nextPageToken"].as_str().map(str::to_owned) else {
                break;
            };
            if page_token.as_deref() == Some(next.as_str()) {
                break;
            }
            page_token = Some(next);
        }
        return parse_provider_models(provider, &serde_json::json!({ "models": all_models }));
    }

    // OpenAI-compatible catalogs may paginate with has_more/last_id. Fetch
    // every page instead of silently showing only the first page.
    let mut next_after: Option<String> = None;
    let mut all_models = Vec::new();
    loop {
        let mut request = client.get(&url).bearer_auth(api_key);
        if let Some(cursor) = next_after.as_deref() {
            request = request.query(&[("after", cursor)]);
        }
        let response = request
            .send()
            .map_err(|e| format!("{provider} model-list request failed: {e}"))?;
        let status = response.status();
        let body: serde_json::Value = response
            .json()
            .map_err(|e| format!("Invalid {provider} model-list response ({status}): {e}"))?;
        if !status.is_success() {
            let message = body["error"]["message"]
                .as_str()
                .or_else(|| body["message"].as_str())
                .unwrap_or("provider rejected the model-list request");
            return Err(format!("{provider} HTTP {status}: {message}"));
        }
        let page = body["data"]
            .as_array()
            .or_else(|| body["models"].as_array())
            .ok_or_else(|| format!("{provider} model list did not contain a data/models array"))?;
        let last_id = page
            .last()
            .and_then(|item| item["id"].as_str().or_else(|| item["name"].as_str()))
            .map(str::to_owned);
        all_models.extend(page.iter().cloned());
        if body["has_more"].as_bool() != Some(true) {
            break;
        }
        let Some(cursor) = body["last_id"].as_str().map(str::to_owned).or(last_id) else {
            break;
        };
        if next_after.as_deref() == Some(cursor.as_str()) {
            break;
        }
        next_after = Some(cursor);
    }
    parse_provider_models(provider, &serde_json::json!({ "data": all_models }))
}

pub(crate) fn parse_provider_models(
    provider: &str,
    body: &serde_json::Value,
) -> Result<Vec<ModelInfo>, String> {
    let data = body["data"]
        .as_array()
        .or_else(|| body["models"].as_array())
        .ok_or_else(|| format!("{provider} model list did not contain a data/models array"))?;
    let mut models = Vec::new();
    // Keep every compatible chat model regardless of price. The free flag is
    // only a display annotation; it must never decide whether a model is listed.
    for item in data {
        let raw_id = item["id"].as_str().or_else(|| item["name"].as_str());
        let Some(raw_id) = raw_id else { continue };
        let id = raw_id.strip_prefix("models/").unwrap_or(raw_id);
        if id.trim().is_empty() || !is_chat_model(provider, id, item) {
            continue;
        }
        let name = item["display_name"]
            .as_str()
            .or_else(|| {
                item["name"]
                    .as_str()
                    .filter(|name| !name.starts_with("models/"))
            })
            .unwrap_or(id);
        let pricing = &item["pricing"];
        let prompt_free = pricing["prompt"]
            .as_str()
            .is_some_and(|v| v.parse::<f64>().unwrap_or(1.0) == 0.0)
            || pricing["prompt"].as_f64().is_some_and(|v| v == 0.0);
        let completion_free = pricing["completion"]
            .as_str()
            .is_some_and(|v| v.parse::<f64>().unwrap_or(1.0) == 0.0)
            || pricing["completion"].as_f64().is_some_and(|v| v == 0.0);
        let free = (provider == "Groq" && item["active"].as_bool() != Some(false))
            || (provider == "xKiro" && item["access_tier"].as_str() == Some("free"))
            || id == "openrouter/free"
            || id.ends_with(":free")
            || item["free"].as_bool() == Some(true)
            || (prompt_free && completion_free)
            || (provider == "Together AI" && combined_model_is_free(id, name))
            || (provider == "Google Gemini" && gemini_free_model(id));
        let combined = format!("{} {}", id, name).to_ascii_lowercase();
        let reasoning = item["reasoning"].as_bool() == Some(true)
            || item["supported_parameters"]
                .as_array()
                .is_some_and(|values| values.iter().any(|v| v.as_str() == Some("reasoning")))
            || [
                "reason",
                "thinking",
                "think",
                "deepseek-r",
                "qwq",
                " o1",
                "o3-",
                "o4-",
            ]
            .iter()
            .any(|word| combined.contains(word));
        let coding = [
            "code",
            "coder",
            "codex",
            "devstral",
            "starcoder",
            "codestral",
        ]
        .iter()
        .any(|word| combined.contains(word))
            || combined.contains("gpt-")
            || combined.contains("codellama")
            || (provider == "DeepSeek" && !combined.contains("vl"));
        let text_only = is_text_only(item);
        models.push(ModelInfo {
            id: id.to_string(),
            name: name.to_string(),
            reasoning,
            coding,
            text_only,
            free,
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
    matches!(
        id,
        "gemini-4-hydrogen"
            | "gemini-3.8-flash"
            | "gemini-3.6-flash"
            | "gemini-3.5-flash-lite"
            | "gemini-3.1-flash-lite"
            | "gemini-2.5-flash-lite"
    )
}

pub(crate) fn is_chat_model(provider: &str, id: &str, item: &serde_json::Value) -> bool {
    if provider == "xKiro" {
        return item["modality"]
            .as_str()
            .is_none_or(|modality| modality == "chat")
            && !["embedding", "embed", "rerank", "moderation"]
                .iter()
                .any(|part| id.to_ascii_lowercase().contains(part));
    }
    if provider == "OpenCode" {
        // OpenCode's catalog includes models exposed through several API
        // adapters. Keep entries unless the catalog explicitly rules out
        // Chat Completions; missing adapter metadata is not a reason to hide it.
        return item["api"].as_object().is_none_or(|api| {
            api.contains_key("chat-completions") || api.contains_key("openai-completions")
        });
    }
    if provider == "Mistral" {
        return item["job"].as_str().is_none_or(|job| job == "chat");
    }
    if provider == "Google Gemini" {
        let lower = id.to_ascii_lowercase();
        let supports_generation =
            item["supportedGenerationMethods"]
                .as_array()
                .is_none_or(|methods| {
                    methods
                        .iter()
                        .any(|method| method.as_str() == Some("generateContent"))
                });
        return supports_generation
            && (lower.starts_with("gemini-") || lower.starts_with("models/gemini-"))
            && !["embedding", "tts", "image", "aqa"]
                .iter()
                .any(|part| lower.contains(part));
    }
    if provider == "DeepSeek" {
        return item["api"]
            .as_object()
            .is_none_or(|api| api.contains_key("chat-completions"));
    }
    if provider == "OpenRouter" {
        return item["architecture"]["modality"]
            .as_str()
            .is_none_or(|m| m.contains("->text"))
            && !id.contains("embed")
            && !id.contains("rerank")
            && !id.contains("moderation");
    }
    let lower = id.to_ascii_lowercase();
    ![
        "embedding",
        "embed-",
        "-embed",
        "rerank",
        "whisper",
        "transcribe",
        "speech",
        "tts",
        "moderation",
        "guard",
        "safety",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

pub(crate) fn is_text_only(item: &serde_json::Value) -> bool {
    let input = item["architecture"]["input_modalities"]
        .as_array()
        .or_else(|| item["input_modalities"].as_array());
    let output = item["architecture"]["output_modalities"]
        .as_array()
        .or_else(|| item["output_modalities"].as_array());
    match (input, output) {
        (Some(input), Some(output)) => {
            input.iter().all(|v| v.as_str() == Some("text"))
                && output.iter().all(|v| v.as_str() == Some("text"))
        }
        _ => false,
    }
}

pub(crate) fn perplexity_models() -> Vec<ModelInfo> {
    [
        "sonar",
        "sonar-pro",
        "sonar-reasoning",
        "sonar-reasoning-pro",
        "sonar-deep-research",
    ]
    .iter()
    .map(|id| ModelInfo {
        id: (*id).to_string(),
        name: (*id).to_string(),
        reasoning: id.contains("reasoning"),
        coding: false,
        text_only: true,
        free: false,
    })
    .collect()
}

#[cfg(test)]
pub(crate) fn parse_opencode_models(body: &serde_json::Value) -> Result<Vec<ModelInfo>, String> {
    parse_provider_models("OpenCode", body)
}
