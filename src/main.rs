use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind},
    execute,
    event::{DisableMouseCapture, EnableMouseCapture},
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, Wrap},
    Frame,
};
use serde::{Deserialize, Serialize};
mod bunny;
mod system_prompt;
use bunny::{animation::BunnyState, renderer::BunnyWidget};
use std::{
    fs,
    io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

#[derive(Clone, Serialize, Deserialize)]
struct Config {
    provider: String,
    base_url: String,
    model: String,
    api_key: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            provider: String::new(),
            base_url: String::new(),
            model: String::new(),
            api_key: String::new(),
        }
    }
}
fn config_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from("."))
        .join("lazy-cli").join("config.toml")
}
fn load_config() -> Config {
    fs::read_to_string(config_path()).ok()
        .and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
}
fn save_config(config: &Config) -> io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    fs::write(&path, toml::to_string_pretty(config).unwrap_or_default())?;
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[derive(Clone)]
struct Message { role: String, content: String }

#[derive(Clone, Debug, PartialEq, Eq)]
struct ModelInfo {
    id: String,
    name: String,
    reasoning: bool,
    coding: bool,
    text_only: bool,
    free: bool,
}
enum Reply {
    Question { prompt: String, options: Vec<String>, answer_tx: Sender<String> },
    Finished(Result<(String, u64, u64), String>),
    Models(Result<Vec<ModelInfo>, String>),
}
struct PendingQuestion { prompt: String, options: Vec<String> }
#[derive(Clone, Copy)]
struct ProviderPreset { name: &'static str, base_url: &'static str, model: &'static str }
const PROVIDERS: &[ProviderPreset] = &[
    ProviderPreset { name: "OpenAI", base_url: "https://api.openai.com/v1", model: "gpt-4.1-mini" },
    ProviderPreset { name: "OpenCode", base_url: "https://opencode.ai/inference/openai/v1", model: "kimi-k3" },
    ProviderPreset { name: "OpenRouter", base_url: "https://openrouter.ai/api/v1", model: "openai/gpt-4.1-mini" },
    ProviderPreset { name: "Google Gemini", base_url: "https://generativelanguage.googleapis.com/v1beta/openai/", model: "gemini-2.5-flash" },
    ProviderPreset { name: "DeepSeek", base_url: "https://api.deepseek.com", model: "deepseek-v4-flash" },
    ProviderPreset { name: "Mistral", base_url: "https://api.mistral.ai/v1", model: "mistral-small-4-0-26-03" },
    ProviderPreset { name: "Groq", base_url: "https://api.groq.com/openai/v1", model: "openai/gpt-oss-120b" },
    ProviderPreset { name: "xAI", base_url: "https://api.x.ai/v1", model: "grok-3-mini" },
    ProviderPreset { name: "Together AI", base_url: "https://api.together.ai/v1", model: "meta-llama/Llama-3.3-70B-Instruct-Turbo" },
    ProviderPreset { name: "Perplexity", base_url: "https://api.perplexity.ai", model: "sonar-pro" },
];
fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Percentage((100 - percent_y) / 2), Constraint::Percentage(percent_y), Constraint::Percentage((100 - percent_y) / 2)])
        .split(area);
    Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Percentage((100 - percent_x) / 2), Constraint::Percentage(percent_x), Constraint::Percentage((100 - percent_x) / 2)])
        .split(vertical[1])[1]
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode { Plan, Build }
impl Mode {
    fn label(self) -> &'static str { match self { Self::Plan => "PLAN", Self::Build => "BUILD" } }
    fn next(self) -> Self { match self { Self::Plan => Self::Build, Self::Build => Self::Plan } }
}

struct App {
    config: Config,
    messages: Vec<Message>,
    logs: Vec<String>,
    input: String,
    setup: bool,
    setup_field: usize,
    setup_values: [String; 4],
    busy: bool,
    mode: Mode,
    pending_question: Option<PendingQuestion>,
    question_answer_tx: Option<Sender<String>>,
    custom_answer_mode: bool,
    provider_picker: bool,
    provider_key_modal: bool,
    model_picker: bool,
    models: Vec<ModelInfo>,
    model_selected: usize,
    model_row_rects: Vec<Rect>,
    provider_selected: usize,
    provider_key_input: String,
    provider_row_rects: Vec<Rect>,
    status: String,
    tokens: u64,
    cached: u64,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    tick: usize,
    should_quit: bool,
}
impl App {
    fn new() -> Self {
        let config = load_config();
        let setup = false;
        let setup_values = [
            config.provider.clone(), config.base_url.clone(),
            config.model.clone(), String::new()
        ];
        let (tx, rx) = mpsc::channel();
        Self { config, messages: vec![], logs: vec!["Bunny is resting.".into()], input: String::new(), setup, setup_field: 0,
            setup_values, busy: false, mode: Mode::Build, pending_question: None, question_answer_tx: None, custom_answer_mode: false,
            provider_picker: false, provider_key_modal: false, model_picker: false, models: Vec::new(), model_selected: 0, model_row_rects: Vec::new(), provider_selected: 0, provider_key_input: String::new(), provider_row_rects: Vec::new(),
            status: "Ready".into(), tokens: 0, cached: 0,
            tx, rx, tick: 0, should_quit: false }
    }
    fn submit(&mut self) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.busy { return; }
        self.input.clear();
        if (text.starts_with('/') && "/provider".starts_with(&text)) || text == "/provider" || text == "/setup" {
            self.open_provider_picker();
            return;
        }
        if text == "/models" && !self.config.provider.is_empty() && !self.config.api_key.is_empty() { self.fetch_provider_models(); return; }
        if text == "/system" {
            let path = system_prompt::project_prompt_path();
            let prompt = system_prompt::load_project_prompt();
            let detail = if prompt.trim().is_empty() { "systemprompt.md is empty. Add your project instructions to this file; changes are loaded on the next message.".to_string() } else { format!("Project instructions loaded from {} ({} characters).", path.display(), prompt.chars().count()) };
            self.messages.push(Message { role: "assistant".into(), content: detail });
            return;
        }
        if text == "/quit" || text == "/exit" { self.should_quit = true; return; }
        if text == "/clear" { self.messages.clear(); self.status = "Conversation cleared".into(); return; }
        if text == "/help" {
            self.messages.push(Message { role: "assistant".into(), content:
                "Commands: /provider, /models, /system, /clear, /help, /quit".into() });
            return;
        }
        if self.pending_question.is_some() {
            if !self.custom_answer_mode {
                if let Ok(number) = text.parse::<usize>() {
                    if self.pending_question.as_ref().is_some_and(|q| number == q.options.len() + 1) {
                        self.custom_answer_mode = true;
                        self.status = "Type your custom answer".into();
                        return;
                    }
                }
            }
            let answer = self.resolve_question_answer(&text);
            if let Some(tx) = self.question_answer_tx.take() { let _ = tx.send(answer); }
            self.pending_question = None;
            self.input.clear();
            self.busy = true;
            self.status = "Thinking".into();
            self.logs.push("Question answered.".into());
            return;
        }
        self.messages.push(Message { role: "user".into(), content: text.clone() });
        self.logs.push("Message sent.".into());
        if self.config.api_key.is_empty() {
            self.messages.push(Message { role: "assistant".into(), content:
                "No API key configured. Type / or run /provider to connect a provider.".into() });
            return;
        }
        if self.config.model.is_empty() {
            self.messages.push(Message { role: "assistant".into(), content:
                "Select a model first. Run /models.".into() });
            self.fetch_provider_models();
            return;
        }
        self.busy = true;
        self.status = "Thinking".into();
        self.logs.push("Bunny started working.".into());
        let config = self.config.clone();
        let history: Vec<(String, String)> = self.messages.iter()
            .map(|m| (m.role.clone(), m.content.clone())).collect();
        let tx = self.tx.clone();
        let mode = self.mode;
        thread::spawn(move || {
            let project_prompt = system_prompt::load_project_prompt();
            let result = send_chat(&config, &history, mode, &project_prompt, &tx);
            let _ = tx.send(Reply::Finished(result));
        });
    }
    fn open_provider_picker(&mut self) {
        self.provider_picker = true;
        self.provider_key_modal = false;
        self.provider_selected = 0;
        self.provider_key_input.clear();
        self.status = "Choose an AI provider".into();
    }
    fn choose_provider(&mut self, index: usize) {
        if index >= PROVIDERS.len() { return; }
        self.provider_selected = index;
        self.provider_picker = false;
        self.provider_key_modal = true;
        self.provider_key_input.clear();
        self.status = format!("Enter your {} API key", PROVIDERS[index].name);
    }
    fn save_provider_key(&mut self) {
        let key = self.provider_key_input.trim().to_string();
        if key.is_empty() {
            self.status = "Enter an API key before continuing".into();
            return;
        }
        let provider = PROVIDERS[self.provider_selected];
        self.config.provider = provider.name.to_string();
        self.config.base_url = provider.base_url.to_string();
        self.config.model.clear();
        self.config.api_key = key;
        match save_config(&self.config) {
            Ok(()) => {
                self.provider_key_modal = false;
                self.provider_picker = false;
                self.provider_key_input.clear();
                self.status = format!("{} is ready to use", provider.name);
                self.logs.push(format!("{} provider configured.", provider.name));
                self.fetch_provider_models();
            }
            Err(error) => self.status = format!("Could not save provider: {error}"),
        }
    }
    fn fetch_provider_models(&mut self) {
        self.status = format!("Loading {} models…", self.config.provider);
        let tx = self.tx.clone();
        let key = self.config.api_key.clone();
        let provider = self.config.provider.clone();
        let base_url = self.config.base_url.clone();
        thread::spawn(move || {
            let result = fetch_provider_models(&provider, &base_url, &key);
            let _ = tx.send(Reply::Models(result));
        });
    }
    fn select_model(&mut self, index: usize) {
        if let Some(model) = self.models.get(index) {
            self.config.model = model.id.clone();
            match save_config(&self.config) {
                Ok(()) => { self.model_picker = false; self.status = format!("{} model selected: {}", self.config.provider, model.id); self.logs.push(format!("Model changed to {}.", model.id)); }
                Err(error) => self.status = format!("Could not save model: {error}"),
            }
        }
    }
    fn resolve_question_answer(&self, text: &str) -> String {
        let trimmed = text.trim();
        if self.custom_answer_mode { return trimmed.to_string(); }
        if let Ok(number) = trimmed.parse::<usize>() {
            if number > 0 {
                if let Some(question) = &self.pending_question {
                    if number <= question.options.len() { return question.options[number - 1].clone(); }
                }
            }
        }
        trimmed.to_string()
    }
    fn poll_reply(&mut self) {
        while let Ok(reply) = self.rx.try_recv() {
            match reply {
                Reply::Question { prompt, options, answer_tx } => {
                    self.busy = false;
                    self.status = "Waiting for your answer".into();
                    self.logs.push("Agent asked a question.".into());
                    self.pending_question = Some(PendingQuestion { prompt, options });
                    self.question_answer_tx = Some(answer_tx);
                    self.custom_answer_mode = false;
                }
                Reply::Models(result) => {
                    match result {
                        Ok(models) if models.is_empty() => self.status = format!("No compatible chat models are available for {}.", self.config.provider),
                        Ok(models) => {
                            self.models = models;
                            self.model_selected = self.models.iter().position(|model| model.id == self.config.model).unwrap_or(0);
                            self.model_picker = true;
                            self.status = format!("{} {} models available", self.models.len(), self.config.provider);
                        }
                        Err(error) => { self.status = format!("Could not load OpenCode models: {error}"); self.logs.push(format!("{} model discovery failed.", self.config.provider)); }
                    }
                }
                Reply::Finished(result) => {
                    self.busy = false;
                    self.pending_question = None;
                    self.question_answer_tx = None;
                    self.custom_answer_mode = false;
                    match result {
                        Ok((answer, tokens, cached)) => {
                            self.tokens += tokens;
                            self.cached += cached;
                            self.messages.push(Message { role: "assistant".into(), content: answer });
                            self.status = "Ready".into();
                            self.logs.push("Response received. Bunny is resting.".into());
                        }
                        Err(error) => {
                            self.messages.push(Message { role: "assistant".into(), content: format!("Request failed: {error}") });
                            self.status = "Request failed".into();
                            self.logs.push("Request failed.".into());
                        }
                    }
                }
            }
        }
    }
    fn save_setup(&mut self) {
        self.config.provider = self.setup_values[0].trim().to_string();
        self.config.base_url = self.setup_values[1].trim().trim_end_matches('/').to_string();
        self.config.model = self.setup_values[2].trim().to_string();
        self.config.api_key = self.setup_values[3].trim().to_string();
        if self.config.provider.is_empty()
            || self.config.base_url.is_empty()
            || self.config.model.is_empty()
            || self.config.api_key.is_empty()
        {
            self.status = "Complete all provider fields before saving.".into();
            return;
        }
        match save_config(&self.config) {
            Ok(()) => { self.setup = false; self.status = "Provider configured".into(); self.logs.push("Provider configuration saved.".into()); }
            Err(e) => self.status = format!("Could not save config: {e}"),
        }
    }
}
fn fetch_provider_models(provider: &str, base_url: &str, api_key: &str) -> Result<Vec<ModelInfo>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build().map_err(|e| e.to_string())?;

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

fn parse_provider_models(provider: &str, body: &serde_json::Value) -> Result<Vec<ModelInfo>, String> {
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

fn combined_model_is_free(id: &str, name: &str) -> bool {
    format!("{id} {name}").to_ascii_lowercase().contains("free")
}

fn gemini_free_model(id: &str) -> bool {
    matches!(id,
        "gemini-4-hydrogen"
        | "gemini-3.8-flash"
        | "gemini-3.6-flash"
        | "gemini-3.5-flash-lite"
        | "gemini-3.1-flash-lite"
        | "gemini-2.5-flash-lite"
    )
}

fn is_chat_model(provider: &str, id: &str, item: &serde_json::Value) -> bool {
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

fn is_text_only(item: &serde_json::Value) -> bool {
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

fn perplexity_models() -> Vec<ModelInfo> {
    ["sonar", "sonar-pro", "sonar-reasoning", "sonar-reasoning-pro", "sonar-deep-research"]
        .iter().map(|id| ModelInfo {
            id: (*id).to_string(), name: (*id).to_string(),
            reasoning: id.contains("reasoning"), coding: false, text_only: true, free: false,
        }).collect()
}

fn parse_opencode_models(body: &serde_json::Value) -> Result<Vec<ModelInfo>, String> {
    parse_provider_models("OpenCode", body)
}

fn send_chat(config: &Config, history: &[(String, String)], mode: Mode, project_prompt: &str, ui_tx: &Sender<Reply>) -> Result<(String, u64, u64), String> {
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

fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(14),
            Constraint::Min(5),
            Constraint::Length(4),
        ])
        .split(area);

    draw_header(frame, rows[0], app);
    if app.setup {
        draw_setup(frame, rows[1], app);
    } else {
        draw_conversation(frame, rows[1], app);
    }
    draw_input(frame, rows[2], app);
    if app.model_picker { draw_model_picker(frame, app); }
    else if app.provider_picker || app.provider_key_modal {
        draw_provider_overlay(frame, app);
    } else if app.input.starts_with('/') && app.pending_question.is_none() {
        draw_command_menu(frame, app);
    }
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let outer = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(" lazy cli ");
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
        .split(inner);

    let brand = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Length(1), Constraint::Min(1)])
        .split(columns[0]);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("lazy", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
            Span::styled(" cli", Style::default().fg(Color::Gray)),
        ])),
        brand[0],
    );
    frame.render_widget(
        Paragraph::new("a little space for big ideas.")
            .style(Style::default().fg(Color::DarkGray)),
        brand[1],
    );

    let bunny_state = if app.busy {
        BunnyState::Working
    } else {
        BunnyState::Idle
    };
    let log_lines: Vec<Line> = app.logs.iter().rev().take(5).rev().map(|entry| log_line(entry)).collect();
    frame.render_widget(
        Paragraph::new(Text::from(log_lines))
            .block(Block::default().borders(Borders::TOP).border_style(Style::default().fg(Color::DarkGray)).title(" logs "))
            .wrap(Wrap { trim: true }),
        brand[2],
    );

    let room = Layout::default()
        .direction(Direction::Vertical)
         .constraints([Constraint::Length(1), Constraint::Length(1), Constraint::Length(1), Constraint::Min(1)])
        .split(columns[1]);

    frame.render_widget(
        Paragraph::new(format!("{} · Shift+Tab to switch", app.mode.label()))
            .style(Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
        room[0],
    );
    let progress_title = if app.busy {
        "thinking · progress not provided by model"
    } else if app.pending_question.is_some() {
        "waiting for your answer"
    } else {
        "all quiet · waiting for you"
    };
    frame.render_widget(
        Paragraph::new(progress_title).style(Style::default().fg(Color::DarkGray)),
        room[1],
    );

    let bar = if app.busy {
        let phase = app.tick % 12;
        let start = phase.min(8);
        let mut cells = vec!['─'; 12];
        for cell in cells.iter_mut().skip(start).take(4) { *cell = '━'; }
        format!("[{}]", cells.into_iter().collect::<String>())
    } else {
        "[────────────]".to_string()
    };
    frame.render_widget(
        Paragraph::new(bar).style(Style::default().fg(if app.busy { Color::White } else { Color::DarkGray })),
        room[2],
    );

    frame.render_widget(
        BunnyWidget { state: bunny_state, tick: app.tick },
        room[3],
    );
}

fn semantic_color(text: &str) -> Color {
    let trimmed = text.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.starts_with('-') || lower.starts_with("deleted:") || lower.starts_with("removed:") {
        Color::Red
    } else if trimmed.starts_with('+') || ["added:", "created:", "finished", "completed", "success", "done"]
        .iter().any(|word| lower.starts_with(word)) {
        Color::Green
    } else if ["error", "failed", "failure", "request failed", "could not", "denied"]
        .iter().any(|word| lower.contains(word)) {
        Color::Red
    } else if ["warning", "deprecated", "pending"]
        .iter().any(|word| lower.starts_with(word)) {
        Color::Yellow
    } else if trimmed.starts_with("```") {
        Color::Cyan
    } else {
        Color::Gray
    }
}

fn conversation_lines(messages: &[Message], busy: bool) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for message in messages.iter().filter(|message| message.role == "assistant") {
        if message.content.is_empty() {
            lines.push(Line::from(Span::styled("(empty response)".to_string(), Style::default().fg(Color::DarkGray))));
        } else {
            lines.extend(message.content.lines().map(|line| {
                Line::from(Span::styled(line.to_string(), Style::default().fg(semantic_color(line))))
            }));
        }
        lines.push(Line::from(""));
    }
    if lines.is_empty() {
        let placeholder = if busy { "Waiting for the API response…" } else { "AI responses will appear here." };
        lines.push(Line::from(Span::styled(placeholder.to_string(), Style::default().fg(Color::DarkGray))));
    }
    lines
}

fn log_line(entry: &str) -> Line<'static> {
    Line::from(Span::styled(entry.to_string(), Style::default().fg(semantic_color(entry))))
}

fn draw_conversation(frame: &mut Frame, area: Rect, app: &App) {
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(78), Constraint::Percentage(22)]).split(area);
    let lines = conversation_lines(&app.messages, app.busy);
    if let Some(question) = &app.pending_question {
        let qrows = Layout::default().direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length((question.options.len() as u16 + 3).min(11))])
            .split(cols[0]);
        let visible_height = qrows[0].height.saturating_sub(2) as usize;
        let scroll = lines.len().saturating_sub(visible_height) as u16;
        let chat = Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0))
            .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)).title(" conversation "));
        frame.render_widget(chat, qrows[0]);
        let mut rows = vec![Row::new(vec![Cell::from("#"), Cell::from("Answer")])];
        for (i, option) in question.options.iter().enumerate() {
            rows.push(Row::new(vec![Cell::from((i + 1).to_string()), Cell::from(option.as_str())]));
        }
        rows.push(Row::new(vec![Cell::from((question.options.len() + 1).to_string()), Cell::from("Custom answer")]));
        let table = Table::new(rows, [Constraint::Length(4), Constraint::Min(10)])
            .header(Row::new(vec!["#", "Answer"]).style(Style::default().add_modifier(Modifier::BOLD)))
            .block(Block::default().borders(Borders::ALL).title(format!(" question · {}", question.prompt)))
            .column_spacing(1);
        frame.render_widget(table, qrows[1]);
    } else {
        let visible_height = cols[0].height.saturating_sub(2) as usize;
        let scroll = lines.len().saturating_sub(visible_height) as u16;
        let chat = Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0))
            .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)).title(" conversation "));
        frame.render_widget(chat, cols[0]);
    }
    let stats = vec![
        Line::from(Span::styled("TOKENS", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(app.tokens.to_string(), Style::default().add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from(Span::styled("CACHED CONTEXT", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(app.cached.to_string(), Style::default().add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from(Span::styled(app.status.as_str(), Style::default().fg(Color::Gray))),
    ];
    frame.render_widget(Paragraph::new(stats).block(Block::default().borders(Borders::ALL).title(" usage ")), cols[1]);
}
fn draw_command_menu(frame: &mut Frame, app: &App) {
    let commands = [("/provider", "Choose a provider and enter its API key"), ("/models", "Refresh and choose a model"), ("/system", "Show project instruction file status"), ("/clear", "Clear the conversation"), ("/help", "Show available commands"), ("/quit", "Exit Lazy CLI")];
    let query = app.input.to_lowercase();
    let matches: Vec<_> = commands.iter().filter(|(command, _)| command.starts_with(&query)).collect();
    if matches.is_empty() { return; }
    let area = centered_rect(58, 36, frame.area());
    frame.render_widget(Clear, area);
    let rows = matches.iter().map(|(command, description)| {
        Row::new(vec![Cell::from(*command), Cell::from(*description)])
    });
    let table = Table::new(rows, [Constraint::Length(13), Constraint::Min(12)])
        .header(Row::new(vec!["Command", "Action"]).style(Style::default().add_modifier(Modifier::BOLD)))
        .block(Block::default().borders(Borders::ALL).title(" commands ").border_style(Style::default().fg(Color::DarkGray)))
        .column_spacing(2);
    frame.render_widget(table, area);
}

fn draw_model_picker(frame: &mut Frame, app: &mut App) {
    let area = centered_rect(72, 76, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::White)).title(format!(" {} models · Chat Completions ", app.config.provider));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let visible = inner.height.saturating_sub(2) as usize;
    let start = app.model_selected.saturating_sub(visible.saturating_sub(1));
    let rows = app.models.iter().enumerate().skip(start).take(visible).map(|(i, model)| {
        let marker = if i == app.model_selected { "›" } else { " " };
        let mut tags = Vec::new();
        if model.reasoning { tags.push(Span::styled("Reasoning", Style::default().fg(Color::Magenta))); }
        if model.coding { tags.push(Span::styled("Coding", Style::default().fg(Color::Cyan))); }
        if model.text_only { tags.push(Span::styled("Text-only", Style::default().fg(Color::Gray))); }
        if model.free { tags.push(Span::styled("(free)", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))); }
        let details = if tags.is_empty() {
            Cell::from("General")
        } else {
            Cell::from(Line::from(tags.into_iter().flat_map(|tag| [tag, Span::raw(" · ")].into_iter()).collect::<Vec<_>>()))
        };
        Row::new(vec![Cell::from(format!("{marker} {}", model.name)), Cell::from(format!("{}  ", model.id)).style(Style::default().fg(Color::DarkGray)), details])
            .style(if i == app.model_selected { Style::default().fg(Color::White).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::Gray) })
    });
    let table = Table::new(rows, [Constraint::Percentage(34), Constraint::Percentage(30), Constraint::Percentage(36)]).column_spacing(1);
    app.model_row_rects.clear();
    for i in 0..app.models.len().min(visible) {
        app.model_row_rects.push(Rect { x: inner.x, y: inner.y + i as u16, width: inner.width, height: 1 });
    }
    frame.render_widget(table, Rect { x: inner.x, y: inner.y, width: inner.width, height: inner.height.saturating_sub(1) });
    let footer = "↑/↓: select   Enter: use model   r: refresh   Esc: close";
    frame.render_widget(Paragraph::new(footer).style(Style::default().fg(Color::DarkGray)), Rect { x: inner.x, y: inner.bottom().saturating_sub(1), width: inner.width, height: 1 });
}

fn draw_provider_overlay(frame: &mut Frame, app: &mut App) {
    if app.provider_key_modal {
        let area = centered_rect(58, 30, frame.area());
        frame.render_widget(Clear, area);
        let block = Block::default().borders(Borders::ALL)
            .border_style(Style::default().fg(Color::White))
            .title(format!(" {} API key ", PROVIDERS[app.provider_selected].name));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let masked = "*".repeat(app.provider_key_input.chars().count());
        let lines = vec![
            Line::from("Enter your API key to activate this provider."),
            Line::from(""),
            Line::from(Span::styled(if masked.is_empty() { "API key: " } else { "API key: " }, Style::default().fg(Color::DarkGray))),
            Line::from(Span::styled(masked, Style::default().fg(Color::White))),
            Line::from(""),
            Line::from(Span::styled("Enter: save and use immediately   Esc: back", Style::default().fg(Color::DarkGray))),
        ];
        frame.render_widget(Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }), inner);
    } else if app.provider_picker {
        let area = centered_rect(62, 72, frame.area());
        frame.render_widget(Clear, area);
        let block = Block::default().borders(Borders::ALL)
            .border_style(Style::default().fg(Color::White))
            .title(" choose an AI provider ");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let mut rows = vec![Row::new(vec!["Provider", "API"]).style(Style::default().add_modifier(Modifier::BOLD))];
        for (i, provider) in PROVIDERS.iter().enumerate() {
            let marker = if i == app.provider_selected { "›" } else { " " };
            rows.push(Row::new(vec![
                Cell::from(format!("{} {}", marker, provider.name)),
                Cell::from("OpenAI-compatible"),
            ]).style(if i == app.provider_selected {
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
            } else { Style::default().fg(Color::Gray) }));
        }
        let table = Table::new(rows, [Constraint::Percentage(48), Constraint::Percentage(52)])
            .column_spacing(2);
        app.provider_row_rects.clear();
        for i in 0..PROVIDERS.len() {
            app.provider_row_rects.push(Rect {
                x: inner.x, y: inner.y + 1 + i as u16,
                width: inner.width, height: 1,
            });
        }
        frame.render_widget(table, inner);
        let footer = "↑/↓: select   Enter: continue   Esc: close   Click: choose";
        let footer_area = Rect { x: inner.x, y: inner.bottom().saturating_sub(1), width: inner.width, height: 1 };
        frame.render_widget(Paragraph::new(footer).style(Style::default().fg(Color::DarkGray)), footer_area);
    }
}

fn draw_input(frame: &mut Frame, area: Rect, app: &App) {
    let value = if app.setup { &app.setup_values[app.setup_field] } else { &app.input };
    let title = if app.setup { " provider setup " } else if app.pending_question.is_some() { " answer question " } else { " message " };
    let mut lines = Vec::new();

    if app.setup {
        let shown = if app.setup_field == 3 { "*".repeat(value.len()) } else { value.clone() };
        lines.push(Line::from(shown));
        lines.push(Line::from(Span::styled(
            "Tab: next field   Enter: next/save   Esc: cancel",
            Style::default().fg(Color::DarkGray),
        )));
    } else if app.pending_question.is_some() {
        lines.push(Line::from(if value.is_empty() {
            if app.custom_answer_mode { "Type your custom answer..." } else { "Enter a choice number, or select the custom-answer row..." }
        } else { value.as_str() }));
        lines.push(Line::from(Span::styled(
            if app.custom_answer_mode { "Enter: send custom answer" } else { "Enter: select choice or custom answer" },
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        if value.is_empty() {
            lines.push(Line::from(Span::styled(
                "Type a message...",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            lines.push(Line::from(value.as_str()));
        }
        let provider_label = if app.config.provider.is_empty() {
            "No provider · type / to connect".to_string()
        } else {
            format!("{} · {}", app.config.provider, app.config.model)
        };
        lines.push(Line::from(Span::styled(
            provider_label,
            Style::default().fg(Color::DarkGray),
        )));
    }

    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)).title(title)),
        area,
    );
}

fn draw_setup(frame: &mut Frame, area: Rect, app: &App) {
    let fields = ["Provider name", "API base URL", "Model", "API key"];
    let mut lines = vec![
        Line::from(Span::styled("Connect an OpenAI-compatible provider", Style::default().add_modifier(Modifier::BOLD))),
        Line::from("Use the provider's API base URL (for example https://api.openai.com/v1)."),
        Line::from(""),
    ];
    for (i, label) in fields.iter().enumerate() {
        let value = if i == 3 { if app.setup_values[i].is_empty() { "(not set)" } else { "********" } }
            else if app.setup_values[i].is_empty() { "(empty)" } else { app.setup_values[i].as_str() };
        lines.push(Line::from(vec![
            Span::styled(format!("{}  ", label), if i == app.setup_field { Style::default().fg(Color::White).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::DarkGray) }),
            Span::raw(value.to_string()),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("API keys are saved in your user config with restricted file permissions.", Style::default().fg(Color::DarkGray))));
    frame.render_widget(Paragraph::new(Text::from(lines)).block(Block::default().borders(Borders::ALL).title(" setup ")).wrap(Wrap { trim: false }), area);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    run(&mut App::new())?;
    Ok(())
}
fn run(app: &mut App) -> io::Result<()> {
    let mut terminal = ratatui::init();
    execute!(io::stdout(), EnableMouseCapture)?;
    let result = loop {
        app.tick = app.tick.wrapping_add(1);
        app.poll_reply();
        terminal.draw(|f| draw(f, app))?;
        if app.should_quit { break Ok(()); }
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(key) if key.kind == event::KeyEventKind::Press => {
                    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                        app.should_quit = true;
                    } else if app.model_picker {
                        match key.code {
                            KeyCode::Esc => { app.model_picker = false; app.status = "Model selection closed".into(); }
                            KeyCode::Up => app.model_selected = app.model_selected.saturating_sub(1),
                            KeyCode::Down => app.model_selected = (app.model_selected + 1).min(app.models.len().saturating_sub(1)),
                            KeyCode::Enter => app.select_model(app.model_selected),
                            KeyCode::Char('r') => { app.model_picker = false; app.fetch_provider_models(); }
                            _ => {}
                        }
                    } else if app.provider_key_modal {
                        match key.code {
                            KeyCode::Esc => {
                                app.provider_key_modal = false;
                                app.provider_picker = false;
                                app.provider_key_input.clear();
                                app.status = "Provider setup cancelled".into();
                            }
                            KeyCode::Enter => app.save_provider_key(),
                            KeyCode::Backspace => { app.provider_key_input.pop(); }
                            KeyCode::Char(c) => app.provider_key_input.push(c),
                            _ => {}
                        }
                    } else if app.provider_picker {
                        match key.code {
                            KeyCode::Esc => { app.provider_picker = false; app.status = "Provider selection cancelled".into(); }
                            KeyCode::Up => app.provider_selected = app.provider_selected.saturating_sub(1),
                            KeyCode::Down => app.provider_selected = (app.provider_selected + 1).min(PROVIDERS.len() - 1),
                            KeyCode::Enter => app.choose_provider(app.provider_selected),
                            _ => {}
                        }
                    } else if app.setup {
                        match key.code {
                            KeyCode::Esc => app.setup = false,
                            KeyCode::Tab => app.setup_field = (app.setup_field + 1) % 4,
                            KeyCode::Enter => {
                                if app.setup_field < 3 { app.setup_field += 1; } else { app.save_setup(); }
                            }
                            KeyCode::Backspace => { app.setup_values[app.setup_field].pop(); }
                            KeyCode::Char(c) => app.setup_values[app.setup_field].push(c),
                            _ => {}
                        }
                    } else if key.code == KeyCode::BackTab
                        || (key.code == KeyCode::Tab && key.modifiers.contains(KeyModifiers::SHIFT)) {
                        if !app.busy && app.pending_question.is_none() {
                            app.mode = app.mode.next();
                            app.status = format!("{} mode", app.mode.label());
                            app.logs.push(format!("Switched to {} mode.", app.mode.label()));
                        }
                    } else {
                        match key.code {
                            KeyCode::Enter => app.submit(),
                            KeyCode::Esc => app.input.clear(),
                            KeyCode::Backspace => { app.input.pop(); }
                            KeyCode::Char(c) => app.input.push(c),
                            _ => {}
                        }
                    }
                }
                Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => {
                    if app.model_picker {
                        if let Some(index) = app.model_row_rects.iter().position(|r| mouse.column >= r.x && mouse.column < r.right() && mouse.row >= r.y && mouse.row < r.bottom()) {
                            let visible = app.model_row_rects.len();
                            let start = app.model_selected.saturating_sub(visible.saturating_sub(1));
                            app.select_model(start + index);
                        }
                    } else if app.provider_picker {
                        if let Some(index) = app.provider_row_rects.iter().position(|r| {
                            mouse.column >= r.x && mouse.column < r.right()
                                && mouse.row >= r.y && mouse.row < r.bottom()
                        }) {
                            app.choose_provider(index);
                        }
                    }
                }
                _ => {}
            }
        }
    };
    execute!(io::stdout(), DisableMouseCapture)?;
    ratatui::restore();
    result
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_presets_are_complete_and_unique() {
        for (index, provider) in PROVIDERS.iter().enumerate() {
            assert!(!provider.name.trim().is_empty());
            assert!(provider.base_url.starts_with("https://"));
            assert!(!provider.model.trim().is_empty());
            assert!(!PROVIDERS[..index].iter().any(|other| other.name == provider.name));
        }
    }

    #[test]
    fn default_config_does_not_claim_a_provider_is_connected() {
        let config = Config::default();
        assert!(config.provider.is_empty());
        assert!(config.base_url.is_empty());
        assert!(config.model.is_empty());
        assert!(config.api_key.is_empty());
    }

    #[test]
    fn opencode_model_parser_filters_to_chat_completions() {
        let body = serde_json::json!({ "data": [
            { "id": "kimi-k3", "name": "Kimi K3", "api": { "chat-completions": {} } },
            { "id": "gpt-6-sol", "name": "GPT 6 Sol", "api": { "responses": {} } },
            { "id": "claude-sonnet", "name": "Claude", "api": { "messages": {} } }
        ]});
        let models = parse_opencode_models(&body).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "kimi-k3");
    }

    #[test]
    fn openrouter_models_include_free_and_capability_tags() {
        let body = serde_json::json!({ "data": [
            { "id": "deepseek/deepseek-r1:free", "name": "DeepSeek R1", "architecture": { "input_modalities": ["text"], "output_modalities": ["text"], "modality": "text->text" }, "pricing": { "prompt": "0", "completion": "0" } },
            { "id": "openai/gpt-4.1", "name": "GPT 4.1", "architecture": { "input_modalities": ["text"], "output_modalities": ["text"], "modality": "text->text" }, "pricing": { "prompt": "0.00001", "completion": "0.00002" } }
        ]});
        let models = parse_provider_models("OpenRouter", &body).unwrap();
        assert_eq!(models.len(), 2);
        assert!(models[0].free);
        assert!(models[0].reasoning);
        assert!(models.iter().any(|m| m.id == "openai/gpt-4.1" && m.coding));
    }

    #[test]
    fn gemini_free_tier_models_are_tagged_without_tagging_paid_models() {
        assert!(gemini_free_model("gemini-4-hydrogen"));
        assert!(gemini_free_model("gemini-3.8-flash"));
        assert!(!gemini_free_model("gemini-4-carbon"));
        assert!(!gemini_free_model("gemini-4-neon"));
    }

    #[test]
    fn provider_model_catalog_filters_non_chat_models() {
        let body = serde_json::json!({ "data": [
            { "id": "llama-3.3-70b", "active": true },
            { "id": "whisper-large-v3" },
            { "id": "text-embedding-3-large" }
        ]});
        let models = parse_provider_models("Groq", &body).unwrap();
        assert_eq!(models.len(), 1);
        assert!(models[0].free);
    }

    #[test]
    fn semantic_colors_mark_additions_and_success_green() {
        assert_eq!(semantic_color("+ new file"), Color::Green);
        assert_eq!(semantic_color("Finished successfully"), Color::Green);
        assert_eq!(semantic_color("Added: feature"), Color::Green);
    }

    #[test]
    fn semantic_colors_mark_deletions_and_errors_red() {
        assert_eq!(semantic_color("- removed line"), Color::Red);
        assert_eq!(semantic_color("Deleted: old file"), Color::Red);
        assert_eq!(semantic_color("Request failed: timeout"), Color::Red);
    }

    #[test]
    fn semantic_colors_mark_warnings_yellow() {
        assert_eq!(semantic_color("Warning: deprecated API"), Color::Yellow);
    }

    #[test]
    fn api_assistant_response_is_rendered_in_conversation_lines() {
        let messages = vec![
            Message { role: "user".into(), content: "hello".into() },
            Message { role: "assistant".into(), content: "API response text".into() },
        ];
        let rendered = conversation_lines(&messages, false);
        let text = rendered.iter().map(|line| line.to_string()).collect::<Vec<_>>().join("\n");
        assert!(text.contains("API response text"));
        assert!(!text.contains("hello"));
    }

    #[test]
    fn conversation_shows_waiting_placeholder_while_api_is_pending() {
        let rendered = conversation_lines(&[], true);
        let text = rendered.iter().map(|line| line.to_string()).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Waiting for the API response"));
    }

    #[test]
    fn mode_switches_in_both_directions() {
        assert_eq!(Mode::Plan.next(), Mode::Build);
        assert_eq!(Mode::Build.next(), Mode::Plan);
    }
}
