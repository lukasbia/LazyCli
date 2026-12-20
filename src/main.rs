use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind},
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
#[cfg(test)]
use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
mod automation;
mod chat;
mod commands;
mod computer;
mod providers;
mod sessions;
mod storage;
mod summarizer;
mod system_prompt;
mod terminal;
mod ui;
mod usage;
use chat::send_chat;
use providers::fetch_provider_models;
#[cfg(test)]
use providers::{
    gemini_free_model, parse_opencode_models, parse_provider_models, perplexity_models,
};
use std::{
    fs, io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
use ui::draw;
#[cfg(test)]
use ui::{conversation_lines, semantic_color};

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct ProviderProfile {
    pub(crate) base_url: String,
    pub(crate) model: String,
    pub(crate) api_key: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Config {
    pub(crate) provider: String,
    pub(crate) base_url: String,
    pub(crate) model: String,
    pub(crate) api_key: String,
    #[serde(default)]
    pub(crate) providers: BTreeMap<String, ProviderProfile>,
    #[serde(default = "default_thinking_level")]
    pub(crate) thinking_level: String,
}
fn default_thinking_level() -> String {
    "medium".into()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: String::new(),
            base_url: String::new(),
            model: String::new(),
            api_key: String::new(),
            providers: BTreeMap::new(),
            thinking_level: default_thinking_level(),
        }
    }
}
fn config_path() -> PathBuf {
    storage::config_path()
}
fn load_config() -> Config {
    let mut config = fs::read_to_string(config_path())
        .ok()
        .and_then(|s| toml::from_str::<Config>(&s).ok())
        .unwrap_or_default();
    // Import the active provider from older single-provider configuration files.
    if !config.provider.is_empty()
        && !config.api_key.is_empty()
        && !config.providers.contains_key(&config.provider)
    {
        config.providers.insert(
            config.provider.clone(),
            ProviderProfile {
                base_url: config.base_url.clone(),
                model: config.model.clone(),
                api_key: config.api_key.clone(),
            },
        );
        let _ = save_config(&config);
    }
    config
}
fn save_config(config: &Config) -> io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, toml::to_string_pretty(config).unwrap_or_default())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Message {
    pub(crate) role: String,
    pub(crate) content: String,
    #[serde(default)]
    pub(crate) duration_ms: u64,
    #[serde(default)]
    pub(crate) tokens: u64,
    #[serde(default)]
    pub(crate) completed_at: String,
}
impl Message {
    fn new(role: &str, content: String) -> Self {
        Self {
            role: role.into(),
            content,
            duration_ms: 0,
            tokens: 0,
            completed_at: String::new(),
        }
    }
    fn assistant_with_metrics(
        content: String,
        duration_ms: u64,
        tokens: u64,
        completed_at: String,
    ) -> Self {
        Self {
            role: "assistant".into(),
            content,
            duration_ms,
            tokens,
            completed_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ModelInfo {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) reasoning: bool,
    pub(crate) coding: bool,
    pub(crate) text_only: bool,
    pub(crate) free: bool,
}
enum Reply {
    Question {
        prompt: String,
        options: Vec<String>,
        answer_tx: Sender<String>,
    },
    Finished(Result<(String, u64, u64), String>),
    Models(Result<Vec<ModelInfo>, String>),
    SessionTitle {
        path: PathBuf,
        title: String,
    },
}
pub(crate) struct PendingQuestion {
    prompt: String,
    options: Vec<String>,
}
#[derive(Clone, Copy)]
pub(crate) struct ProviderPreset {
    name: &'static str,
    base_url: &'static str,
    model: &'static str,
}
pub(crate) const PROVIDERS: &[ProviderPreset] = &[
    ProviderPreset {
        name: "Anthropic",
        base_url: "https://api.anthropic.com/v1",
        model: "claude-sonnet-4-5",
    },
    ProviderPreset {
        name: "OpenAI",
        base_url: "https://api.openai.com/v1",
        model: "gpt-4.1-mini",
    },
    ProviderPreset {
        name: "xKiro",
        base_url: "https://api.xkiro.com/v1",
        model: "google/gemini-4-neon",
    },
    ProviderPreset {
        name: "OpenCode",
        base_url: "https://opencode.ai/inference/openai/v1",
        model: "kimi-k3",
    },
    ProviderPreset {
        name: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        model: "openai/gpt-4.1-mini",
    },
    ProviderPreset {
        name: "Google Gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai/",
        model: "gemini-2.5-flash",
    },
    ProviderPreset {
        name: "DeepSeek",
        base_url: "https://api.deepseek.com",
        model: "deepseek-v4-flash",
    },
    ProviderPreset {
        name: "Mistral",
        base_url: "https://api.mistral.ai/v1",
        model: "mistral-small-4-0-26-03",
    },
    ProviderPreset {
        name: "Groq",
        base_url: "https://api.groq.com/openai/v1",
        model: "openai/gpt-oss-120b",
    },
    ProviderPreset {
        name: "xAI",
        base_url: "https://api.x.ai/v1",
        model: "grok-3-mini",
    },
    ProviderPreset {
        name: "Together AI",
        base_url: "https://api.together.ai/v1",
        model: "meta-llama/Llama-3.3-70B-Instruct-Turbo",
    },
    ProviderPreset {
        name: "Perplexity",
        base_url: "https://api.perplexity.ai",
        model: "sonar-pro",
    },
    ProviderPreset {
        name: "Cerebras",
        base_url: "https://api.cerebras.ai/v1",
        model: "llama-3.3-70b",
    },
    ProviderPreset {
        name: "Fireworks AI",
        base_url: "https://api.fireworks.ai/inference/v1",
        model: "accounts/fireworks/models/llama-v3p3-70b-instruct",
    },
    ProviderPreset {
        name: "SambaNova",
        base_url: "https://api.sambanova.ai/v1",
        model: "Meta-Llama-3.3-70B-Instruct",
    },
    ProviderPreset {
        name: "NVIDIA NIM",
        base_url: "https://integrate.api.nvidia.com/v1",
        model: "meta/llama-3.3-70b-instruct",
    },
    ProviderPreset {
        name: "DeepInfra",
        base_url: "https://api.deepinfra.com/v1/openai",
        model: "meta-llama/Meta-Llama-3.3-70B-Instruct",
    },
    ProviderPreset {
        name: "SiliconFlow",
        base_url: "https://api.siliconflow.com/v1",
        model: "deepseek-ai/DeepSeek-V3.2",
    },
    ProviderPreset {
        name: "Novita AI",
        base_url: "https://api.novita.ai/v3/openai",
        model: "meta-llama/llama-3.3-70b-instruct",
    },
    ProviderPreset {
        name: "Hyperbolic",
        base_url: "https://api.hyperbolic.xyz/v1",
        model: "meta-llama/Llama-3.3-70B-Instruct",
    },
];
pub(crate) fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

pub(crate) struct App {
    pub(crate) config: Config,
    pub(crate) messages: Vec<Message>,
    pub(crate) logs: Vec<String>,
    pub(crate) input: String,
    pub(crate) setup: bool,
    pub(crate) setup_field: usize,
    pub(crate) setup_values: [String; 4],
    pub(crate) busy: bool,
    request_started: Option<Instant>,
    pub(crate) pending_question: Option<PendingQuestion>,
    pub(crate) pending_continue: bool,
    pub(crate) continue_deadline: Option<Instant>,
    pub(crate) question_answer_tx: Option<Sender<String>>,
    pub(crate) custom_answer_mode: bool,
    pub(crate) question_row_rects: Vec<Rect>,
    pub(crate) provider_picker: bool,
    pub(crate) provider_key_modal: bool,
    pub(crate) model_picker: bool,
    pub(crate) models: Vec<ModelInfo>,
    pub(crate) model_selected: usize,
    pub(crate) model_row_rects: Vec<Rect>,
    pub(crate) provider_selected: usize,
    pub(crate) provider_key_input: String,
    pub(crate) provider_row_rects: Vec<(Rect, usize)>,
    pub(crate) status: String,
    pub(crate) tokens: u64,
    pub(crate) cached: u64,
    pub(crate) tx: Sender<Reply>,
    pub(crate) rx: Receiver<Reply>,
    pub(crate) should_quit: bool,
    pub(crate) project_path: Option<PathBuf>,
    pub(crate) project_picker: bool,
    pub(crate) project_input: String,
    pub(crate) project_list: Vec<PathBuf>,
    pub(crate) project_selected: usize,
    pub(crate) session_picker: bool,
    pub(crate) session_list: Vec<sessions::SessionEntry>,
    pub(crate) session_selected: usize,
    pub(crate) active_session_path: Option<PathBuf>,
    pub(crate) conversation_button_rect: Rect,
    pub(crate) conversation_rect: Rect,
    pub(crate) conversation_scroll: Option<u16>,
    pub(crate) overlay_scroll: u16,
    pub(crate) stats_open: bool,
    pub(crate) system_prompt_editor: bool,
    pub(crate) system_prompt_text: String,
    pub(crate) usage_stats: usage::UsageStats,
    pub(crate) automation_open: bool,
    pub(crate) automation: automation::Automation,
    pub(crate) automation_selected: usize,
    pub(crate) automation_editing: bool,
    pub(crate) automation_input: String,
    pub(crate) automation_connect_from: Option<usize>,
    pub(crate) automation_plug_rects: Vec<(Rect, usize, bool)>,
    pub(crate) automation_block_rects: Vec<(Rect, usize)>,
    automation_last_click: Option<(usize, Instant)>,
    pub(crate) automation_queue: VecDeque<String>,
    pub(crate) automation_running: bool,
}
impl App {
    fn new() -> Self {
        let config = load_config();
        let setup = false;
        let setup_values = [
            config.provider.clone(),
            config.base_url.clone(),
            config.model.clone(),
            String::new(),
        ];
        let (tx, rx) = mpsc::channel();
        Self {
            config,
            messages: vec![],
            logs: vec!["Bunny is resting.".into()],
            input: String::new(),
            setup,
            setup_field: 0,
            setup_values,
            busy: false,
            request_started: None,
            pending_question: None,
            pending_continue: false,
            continue_deadline: None,
            question_answer_tx: None,
            custom_answer_mode: false,
            question_row_rects: Vec::new(),
            provider_picker: false,
            provider_key_modal: false,
            model_picker: false,
            models: Vec::new(),
            model_selected: 0,
            model_row_rects: Vec::new(),
            provider_selected: 0,
            provider_key_input: String::new(),
            provider_row_rects: Vec::new(),
            status: "Ready".into(),
            tokens: 0,
            cached: 0,
            tx,
            rx,
            should_quit: false,
            project_path: None,
            project_picker: false,
            project_input: String::new(),
            project_list: Vec::new(),
            project_selected: 0,
            session_picker: false,
            session_list: Vec::new(),
            session_selected: 0,
            active_session_path: None,
            conversation_button_rect: Rect::default(),
            conversation_rect: Rect::default(),
            conversation_scroll: None,
            overlay_scroll: 0,
            stats_open: false,
            system_prompt_editor: false,
            system_prompt_text: String::new(),
            usage_stats: usage::load(),
            automation_open: false,
            automation: automation::load(),
            automation_selected: 0,
            automation_editing: false,
            automation_input: String::new(),
            automation_connect_from: None,
            automation_plug_rects: Vec::new(),
            automation_block_rects: Vec::new(),
            automation_last_click: None,
            automation_queue: VecDeque::new(),
            automation_running: false,
        }
    }
    fn submit(&mut self) {
        let text = self.input.trim().to_string();
        let text = if text.is_empty() && self.pending_continue {
            "continue working".to_string()
        } else {
            text
        };
        if text.is_empty() {
            return;
        }
        self.input.clear();
        if commands::handle(self, &text) {
            return;
        }
        if self.busy {
            return;
        }
        if self.pending_question.is_some() {
            if !self.custom_answer_mode {
                if let Ok(number) = text.parse::<usize>() {
                    if self
                        .pending_question
                        .as_ref()
                        .is_some_and(|q| number == q.options.len() + 1)
                    {
                        self.custom_answer_mode = true;
                        self.status = "Type your custom answer".into();
                        return;
                    }
                }
            }
            let answer = self.resolve_question_answer(&text);
            if let Some(tx) = self.question_answer_tx.take() {
                let _ = tx.send(answer.clone());
            }
            self.messages.push(Message::new("user", answer.clone()));
            self.persist_current_session();
            self.pending_question = None;
            self.pending_continue = false;
            self.continue_deadline = None;
            self.input.clear();
            self.busy = true;
            self.status = "Thinking".into();
            self.logs.push("Question answered.".into());
            return;
        }
        self.messages.push(Message::new("user", text.clone()));
        self.persist_current_session();
        self.logs.push("Message sent.".into());
        if self.config.api_key.is_empty() {
            self.messages.push(Message::new(
                "assistant",
                "No API key configured. Type / or run /provider to connect a provider.".into(),
            ));
            return;
        }
        if self.config.model.is_empty() {
            self.messages.push(Message::new(
                "assistant",
                "Select a model first. Run /model.".into(),
            ));
            self.fetch_provider_models();
            return;
        }
        self.busy = true;
        self.request_started = Some(Instant::now());
        self.status = "Thinking".into();
        self.logs.push("Bunny started working.".into());
        let config = self.config.clone();
        let history: Vec<(String, String)> = self
            .messages
            .iter()
            .map(|m| (m.role.clone(), m.content.clone()))
            .collect();
        let tx = self.tx.clone();
        let project_path = self.project_path.clone();
        let session_path = self.active_session_path.clone();
        thread::spawn(move || {
            let result = send_chat(&config, &history, &tx, project_path);
            if let (Ok((answer, _, _)), Some(path)) = (&result, session_path) {
                if sessions::needs_title(&path) {
                    let mut title_history = history.clone();
                    title_history.push(("assistant".into(), answer.clone()));
                    if let Ok(title) = summarizer::generate_session_title(&title_history) {
                        let _ = tx.send(Reply::SessionTitle { path, title });
                    }
                }
            }
            let _ = tx.send(Reply::Finished(result));
        });
    }
    pub(crate) fn open_automation(&mut self) {
        if !self.automation_running {
            self.automation = automation::load();
        }
        if self.automation.blocks.is_empty() {
            self.automation = automation::Automation::default();
        }
        self.automation_selected = 0;
        self.automation_open = true;
        self.automation_editing = false;
        self.automation_connect_from = None;
        self.status = "Automation editor".into();
    }
    pub(crate) fn run_automation(&mut self) {
        if self.busy {
            self.status = "Wait for the current response before running automation".into();
            return;
        }
        let mut path = Vec::new();
        let mut current = Some(0usize);
        let mut visited = std::collections::HashSet::new();
        while let Some(index) = current {
            if index >= self.automation.blocks.len() || !visited.insert(index) {
                break;
            }
            let message = self.automation.blocks[index].message.trim();
            if !message.is_empty() {
                path.push(message.to_string());
            }
            current = self.automation.blocks[index].next;
        }
        if self.automation.loops == 0 {
            self.status = "Set the loop count above zero before running".into();
            return;
        }
        if path.is_empty() {
            self.status = "Add a message block before running automation".into();
            return;
        }
        self.automation_queue.clear();
        for _ in 0..self.automation.loops.min(100) {
            self.automation_queue.extend(path.iter().cloned());
        }
        self.automation_running = true;
        self.automation_open = false;
        self.status = format!(
            "Running automation · {} messages queued",
            self.automation_queue.len()
        );
        self.submit_next_automation();
    }
    fn submit_next_automation(&mut self) {
        if let Some(message) = self.automation_queue.pop_front() {
            self.input = message;
            self.submit();
        } else {
            self.automation_running = false;
            self.status = "Automation completed".into();
            self.logs.push("Automation completed.".into());
        }
    }
    fn delete_automation_block(&mut self, index: usize) {
        if index >= self.automation.blocks.len() {
            return;
        }
        self.automation.blocks.remove(index);
        for block in &mut self.automation.blocks {
            block.next = match block.next {
                Some(next) if next == index => None,
                Some(next) if next > index => Some(next - 1),
                other => other,
            };
        }
        if self.automation.blocks.is_empty() {
            self.automation.blocks.push(automation::MessageBlock {
                message: String::new(),
                next: None,
            });
        }
        self.automation_selected = self
            .automation_selected
            .min(self.automation.blocks.len() - 1);
        self.automation_connect_from = self.automation_connect_from.and_then(|from| {
            if from == index {
                None
            } else if from > index {
                Some(from - 1)
            } else {
                Some(from)
            }
        });
        self.automation_last_click = None;
        self.save_automation();
        self.status = format!("Deleted block {}", index + 1);
    }
    pub(crate) fn save_automation(&mut self) {
        self.status = match automation::save(&self.automation) {
            Ok(()) => "Automation saved".into(),
            Err(error) => format!("Could not save automation: {error}"),
        };
    }

    pub(crate) fn open_provider_picker(&mut self) {
        self.provider_picker = true;
        self.provider_key_modal = false;
        self.provider_selected = 0;
        self.provider_key_input.clear();
        self.status = "Choose an AI provider".into();
    }
    fn choose_provider(&mut self, index: usize) {
        if index >= PROVIDERS.len() {
            return;
        }
        self.provider_selected = index;
        self.provider_picker = false;
        let provider = PROVIDERS[index];
        if let Some(profile) = self.config.providers.get(provider.name).cloned() {
            self.config.provider = provider.name.to_string();
            self.config.base_url = profile.base_url;
            self.config.model = profile.model;
            self.config.api_key = profile.api_key;
            match save_config(&self.config) {
                Ok(()) => {
                    self.provider_key_modal = false;
                    self.status = format!("{} provider restored", provider.name);
                    self.fetch_provider_models();
                }
                Err(error) => self.status = format!("Could not restore provider: {error}"),
            }
            return;
        }
        self.provider_key_modal = true;
        self.provider_key_input.clear();
        self.status = format!("Enter your {} API key", provider.name);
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
        self.config.providers.insert(
            provider.name.to_string(),
            ProviderProfile {
                base_url: self.config.base_url.clone(),
                model: String::new(),
                api_key: self.config.api_key.clone(),
            },
        );
        match save_config(&self.config) {
            Ok(()) => {
                self.provider_key_modal = false;
                self.provider_picker = false;
                self.provider_key_input.clear();
                self.status = format!("{} is ready to use", provider.name);
                self.logs
                    .push(format!("{} provider configured.", provider.name));
                self.fetch_provider_models();
            }
            Err(error) => self.status = format!("Could not save provider: {error}"),
        }
    }
    pub(crate) fn set_thinking_level(&mut self, level: &str) {
        if !crate::chat::supports_thinking(&self.config) {
            self.status = format!(
                "Thinking levels are not supported by {} / {}.",
                self.config.provider, self.config.model
            );
            return;
        }
        if !["low", "medium", "high"].contains(&level) {
            self.status = "Use /thinking low, /thinking medium, or /thinking high".into();
            return;
        }
        self.config.thinking_level = level.to_string();
        match save_config(&self.config) {
            Ok(()) => {
                self.status = format!("Thinking level set to {level}");
                self.logs
                    .push(format!("Thinking level changed to {level}."));
            }
            Err(error) => self.status = format!("Could not save thinking level: {error}"),
        }
    }
    pub(crate) fn fetch_provider_models(&mut self) {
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
            if let Some(profile) = self.config.providers.get_mut(&self.config.provider) {
                profile.model = self.config.model.clone();
            }
            match save_config(&self.config) {
                Ok(()) => {
                    self.model_picker = false;
                    self.status = format!("{} model selected: {}", self.config.provider, model.id);
                    self.logs.push(format!("Model changed to {}.", model.id));
                }
                Err(error) => self.status = format!("Could not save model: {error}"),
            }
        }
    }
    fn resolve_question_answer(&self, text: &str) -> String {
        let trimmed = text.trim();
        if self.custom_answer_mode {
            return trimmed.to_string();
        }
        if let Ok(number) = trimmed.parse::<usize>() {
            if number > 0 {
                if let Some(question) = &self.pending_question {
                    if number <= question.options.len() {
                        return question.options[number - 1].clone();
                    }
                }
            }
        }
        trimmed.to_string()
    }
    fn poll_reply(&mut self) {
        while let Ok(reply) = self.rx.try_recv() {
            match reply {
                Reply::Question {
                    prompt,
                    options,
                    answer_tx,
                } => {
                    self.busy = false;
                    self.status = "Waiting for your answer".into();
                    self.logs.push("Agent asked a question.".into());
                    let transcript = format!(
                        "Question: {}\n{}",
                        prompt,
                        options
                            .iter()
                            .enumerate()
                            .map(|(i, option)| format!("{}. {}", i + 1, option))
                            .collect::<Vec<_>>()
                            .join("\n")
                    );
                    self.messages.push(Message::new("assistant", transcript));
                    let is_continue = prompt.to_lowercase().contains("continue")
                        || options
                            .iter()
                            .any(|option| option.to_lowercase().contains("continue"));
                    self.pending_question = Some(PendingQuestion { prompt, options });
                    self.pending_continue = is_continue;
                    self.continue_deadline = if is_continue {
                        Some(Instant::now() + Duration::from_secs(10))
                    } else {
                        None
                    };
                    if is_continue {
                        self.status = "Press Enter to continue · automatic in 10 seconds".into();
                    }
                    self.question_answer_tx = Some(answer_tx);
                    self.custom_answer_mode = false;
                }
                Reply::SessionTitle { path, title } => match sessions::set_title(&path, &title) {
                    Ok(()) => self.logs.push(format!("Session named: {title}")),
                    Err(error) => self
                        .logs
                        .push(format!("Could not save session title: {error}")),
                },
                Reply::Models(result) => match result {
                    Ok(models) if models.is_empty() => {
                        self.status = format!(
                            "No compatible chat models are available for {}.",
                            self.config.provider
                        )
                    }
                    Ok(models) => {
                        self.models = models;
                        self.model_selected = self
                            .models
                            .iter()
                            .position(|model| model.id == self.config.model)
                            .unwrap_or(0);
                        self.model_picker = true;
                        self.status = format!(
                            "{} {} models available",
                            self.models.len(),
                            self.config.provider
                        );
                    }
                    Err(error) => {
                        self.status =
                            format!("Could not load {} models: {error}", self.config.provider);
                        self.logs
                            .push(format!("{} model discovery failed.", self.config.provider));
                    }
                },
                Reply::Finished(result) => {
                    self.busy = false;
                    let duration_ms = self
                        .request_started
                        .take()
                        .map(|start| start.elapsed().as_millis() as u64)
                        .unwrap_or(0);
                    let completed_at = chrono::Local::now().format("%H:%M:%S").to_string();
                    self.pending_question = None;
                    self.pending_continue = false;
                    self.continue_deadline = None;
                    self.question_answer_tx = None;
                    self.custom_answer_mode = false;
                    match result {
                        Ok((answer, tokens, cached)) => {
                            self.tokens += tokens;
                            match usage::record(tokens) {
                                Ok(stats) => self.usage_stats = stats,
                                Err(error) => self
                                    .logs
                                    .push(format!("Could not save token usage: {error}")),
                            }
                            self.cached += cached;
                            self.messages.push(Message::assistant_with_metrics(
                                answer,
                                duration_ms,
                                tokens,
                                completed_at.clone(),
                            ));
                            self.persist_current_session();
                            self.status = "Ready".into();
                            self.logs
                                .push("Response received. Bunny is resting.".into());
                        }
                        Err(error) => {
                            self.messages.push(Message::new(
                                "assistant",
                                format!("Request failed: {error}"),
                            ));
                            self.persist_current_session();
                            self.status = "Request failed".into();
                            self.logs.push("Request failed.".into());
                        }
                    }
                    if self.automation_running {
                        self.submit_next_automation();
                    }
                }
            }
        }
    }

    pub(crate) fn open_system_prompt_editor(&mut self) {
        let path = system_prompt::prompt_path();
        match fs::read_to_string(&path) {
            Ok(prompt) => {
                self.system_prompt_text = prompt;
                self.system_prompt_editor = true;
                self.status = format!("Editing {}", path.display());
            }
            Err(error) => {
                self.messages.push(Message::new(
                    "assistant",
                    format!("Could not open {}: {error}", path.display()),
                ));
            }
        }
    }

    fn save_system_prompt(&mut self) {
        let path = system_prompt::prompt_path();
        match fs::write(&path, &self.system_prompt_text) {
            Ok(()) => {
                self.system_prompt_editor = false;
                self.status = "System prompt saved".into();
                self.logs.push("System prompt updated.".into());
            }
            Err(error) => {
                self.status = format!("Could not save system prompt: {error}");
            }
        }
    }

    pub(crate) fn open_stats(&mut self) {
        self.usage_stats = usage::load();
        self.stats_open = true;
    }

    pub(crate) fn open_project_picker(&mut self) {
        self.project_list = sessions::list_projects();
        self.project_selected = 0;
        self.project_input.clear();
        self.project_picker = true;
        self.status = "Choose a project or enter a folder path".into();
    }
    pub(crate) fn open_session_picker(&mut self) {
        self.session_list = sessions::list_sessions();
        self.session_selected = 0;
        self.session_picker = true;
        self.status = "Choose a saved conversation".into();
    }
    pub(crate) fn choose_project(&mut self) {
        let path = if self.project_input.trim().is_empty() {
            self.project_list.get(self.project_selected).cloned()
        } else {
            Some(PathBuf::from(self.project_input.trim()))
        };
        let Some(path) = path else {
            self.status = "Enter a project folder path or select a project".into();
            return;
        };
        match sessions::create_project(&path) {
            Ok(()) => {
                self.project_path = Some(path.clone());
                self.project_picker = false;
                self.project_input.clear();
                self.messages.clear();
                self.active_session_path = None;
                self.conversation_scroll = None;
                self.status = format!("Project opened: {}", path.display());
                self.logs
                    .push(format!("Project opened: {}", path.display()));
            }
            Err(error) => self.status = format!("Could not open project folder: {error}"),
        }
    }
    pub(crate) fn load_selected_session(&mut self) {
        let Some(entry) = self.session_list.get(self.session_selected) else {
            return;
        };
        match sessions::load_session(&entry.path) {
            Ok(data) => {
                self.messages = data.messages;
                self.active_session_path = Some(entry.path.clone());
                self.conversation_scroll = None;
                self.session_picker = false;
                self.status = format!("Loaded conversation: {}", data.title);
                self.logs
                    .push(format!("Conversation loaded: {}", data.title));
            }
            Err(error) => self.status = format!("Could not load conversation: {error}"),
        }
    }

    pub(crate) fn persist_current_session(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        let title = self
            .messages
            .iter()
            .find(|m| m.role == "user")
            .map(|m| m.content.chars().take(56).collect::<String>())
            .unwrap_or_else(|| "Conversation".into());
        let result = if let Some(directory) = self.active_session_path.as_ref() {
            sessions::save_current(directory, &self.messages).map(|_| directory.clone())
        } else {
            sessions::save_session(&title, &self.messages)
        };
        match result {
            Ok(directory) => self.active_session_path = Some(directory),
            Err(error) => self.status = format!("Could not save conversation: {error}"),
        }
    }

    pub(crate) fn start_new_session(&mut self) {
        if self.busy {
            self.status = "Wait for the current response before starting a new session".into();
            return;
        }
        if !self.messages.is_empty() {
            self.persist_current_session();
            self.logs.push("Saved current conversation.".into());
        }
        self.messages.clear();
        self.active_session_path = None;
        self.conversation_scroll = None;
        self.tokens = 0;
        self.cached = 0;
        self.status = "New conversation started".into();
        self.logs.push("Started a new conversation.".into());
    }

    fn save_setup(&mut self) {
        self.config.provider = self.setup_values[0].trim().to_string();
        self.config.base_url = self.setup_values[1]
            .trim()
            .trim_end_matches('/')
            .to_string();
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
            Ok(()) => {
                self.setup = false;
                self.status = "Provider configured".into();
                self.logs.push("Provider configuration saved.".into());
            }
            Err(e) => self.status = format!("Could not save config: {e}"),
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    storage::initialize()?;
    if let Err(error) = summarizer::initialize() {
        eprintln!("FreeCli: summarizer setup unavailable: {error}");
        eprintln!("FreeCli will continue without local memory until the model can be installed.");
    }
    run(&mut App::new())?;
    Ok(())
}
fn run(app: &mut App) -> io::Result<()> {
    let mut terminal = ratatui::init();
    let mut escape_pressed_at: Option<Instant> = None;
    execute!(io::stdout(), EnableMouseCapture)?;
    let result = loop {
        app.poll_reply();
        if app.pending_continue
            && !app.busy
            && app
                .continue_deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
        {
            app.input = "continue working".into();
            app.submit();
        }
        terminal.draw(|f| draw(f, app))?;
        if app.should_quit {
            break Ok(());
        }
        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(key) if key.kind == event::KeyEventKind::Press => {
                    if key.code != KeyCode::Esc {
                        escape_pressed_at = None;
                    }
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && key.code == KeyCode::Char('c')
                    {
                        app.should_quit = true;
                    } else if app.automation_open {
                        if app.automation_editing {
                            match key.code {
                                KeyCode::Esc => {
                                    app.automation_editing = false;
                                    app.automation_input.clear();
                                }
                                KeyCode::Enter => {
                                    if let Some(block) =
                                        app.automation.blocks.get_mut(app.automation_selected)
                                    {
                                        block.message = app.automation_input.clone();
                                    }
                                    app.automation_editing = false;
                                    app.automation_input.clear();
                                    app.save_automation();
                                }
                                KeyCode::Backspace => {
                                    app.automation_input.pop();
                                }
                                KeyCode::Char(c) => app.automation_input.push(c),
                                _ => {}
                            }
                        } else {
                            match key.code {
                                KeyCode::Esc => app.automation_open = false,
                                KeyCode::PageUp => {
                                    app.automation_selected =
                                        app.automation_selected.saturating_sub(5)
                                }
                                KeyCode::PageDown => {
                                    app.automation_selected = (app.automation_selected + 5)
                                        .min(app.automation.blocks.len().saturating_sub(1))
                                }
                                KeyCode::Home => app.automation_selected = 0,
                                KeyCode::End => {
                                    app.automation_selected =
                                        app.automation.blocks.len().saturating_sub(1)
                                }
                                KeyCode::Up => {
                                    app.automation_selected =
                                        app.automation_selected.saturating_sub(1)
                                }
                                KeyCode::Down => {
                                    app.automation_selected = (app.automation_selected + 1)
                                        .min(app.automation.blocks.len().saturating_sub(1))
                                }
                                KeyCode::Char('a') => {
                                    app.automation.blocks.push(automation::MessageBlock {
                                        message: String::new(),
                                        next: None,
                                    });
                                    app.automation_selected = app.automation.blocks.len() - 1;
                                    app.automation_editing = true;
                                }
                                KeyCode::Char('e') | KeyCode::Enter => {
                                    app.automation_input = app
                                        .automation
                                        .blocks
                                        .get(app.automation_selected)
                                        .map(|b| b.message.clone())
                                        .unwrap_or_default();
                                    app.automation_editing = true;
                                }
                                KeyCode::Right => {
                                    app.automation.loops = (app.automation.loops + 1).min(100);
                                    app.save_automation();
                                }
                                KeyCode::Left => {
                                    app.automation.loops = app.automation.loops.saturating_sub(1);
                                    if app.automation.loops == 0 && app.automation_running {
                                        app.automation_queue.clear();
                                        app.automation_running = false;
                                        app.status = "Automation stopped".into();
                                    }
                                    app.save_automation();
                                }
                                KeyCode::Char('s') => app.save_automation(),
                                KeyCode::Char('r') => app.run_automation(),
                                _ => {}
                            }
                        }
                    } else if app.system_prompt_editor {
                        if key.modifiers.contains(KeyModifiers::CONTROL)
                            && key.code == KeyCode::Char('s')
                        {
                            app.save_system_prompt();
                        } else {
                            match key.code {
                                KeyCode::Esc => {
                                    app.system_prompt_editor = false;
                                    app.system_prompt_text.clear();
                                    app.status = "System prompt editing cancelled".into();
                                }
                                KeyCode::PageUp => {
                                    app.overlay_scroll = app.overlay_scroll.saturating_sub(10)
                                }
                                KeyCode::PageDown => {
                                    app.overlay_scroll = app.overlay_scroll.saturating_add(10)
                                }
                                KeyCode::Home => app.overlay_scroll = 0,
                                KeyCode::End => app.overlay_scroll = app.system_prompt_text.lines().count().saturating_sub(1).min(u16::MAX as usize) as u16,
                                KeyCode::Enter => app.system_prompt_text.push('\n'),
                                KeyCode::Backspace => {
                                    app.system_prompt_text.pop();
                                }
                                KeyCode::Char(c)
                                    if !key.modifiers.contains(KeyModifiers::CONTROL) =>
                                {
                                    app.system_prompt_text.push(c)
                                }
                                _ => {}
                            }
                        }
                    } else if app.stats_open {
                        match key.code {
                            KeyCode::Esc | KeyCode::Enter => app.stats_open = false,
                            KeyCode::PageUp | KeyCode::Up => {
                                app.overlay_scroll = app.overlay_scroll.saturating_sub(5)
                            }
                            KeyCode::PageDown | KeyCode::Down => {
                                app.overlay_scroll = app.overlay_scroll.saturating_add(5)
                            }
                            KeyCode::Home => app.overlay_scroll = 0,
                            KeyCode::End => app.overlay_scroll = 17,
                            _ => {}
                        }
                    } else if app.project_picker {
                        match key.code {
                            KeyCode::Esc => {
                                app.project_picker = false;
                                app.project_input.clear();
                            }
                            KeyCode::Up => {
                                app.project_selected = app.project_selected.saturating_sub(1)
                            }
                            KeyCode::Down => {
                                app.project_selected = (app.project_selected + 1)
                                    .min(app.project_list.len().saturating_sub(1))
                            }
                            KeyCode::PageUp => {
                                app.project_selected = app.project_selected.saturating_sub(8)
                            }
                            KeyCode::PageDown => {
                                app.project_selected = (app.project_selected + 8)
                                    .min(app.project_list.len().saturating_sub(1))
                            }
                            KeyCode::Home => app.project_selected = 0,
                            KeyCode::End => {
                                app.project_selected = app.project_list.len().saturating_sub(1)
                            }
                            KeyCode::Enter => app.choose_project(),
                            KeyCode::Backspace => {
                                app.project_input.pop();
                            }
                            KeyCode::Char(c) => app.project_input.push(c),
                            _ => {}
                        }
                    } else if app.session_picker {
                        match key.code {
                            KeyCode::Esc => app.session_picker = false,
                            KeyCode::Up => {
                                app.session_selected = app.session_selected.saturating_sub(1)
                            }
                            KeyCode::Down => {
                                app.session_selected = (app.session_selected + 1)
                                    .min(app.session_list.len().saturating_sub(1))
                            }
                            KeyCode::PageUp => {
                                app.session_selected = app.session_selected.saturating_sub(8)
                            }
                            KeyCode::PageDown => {
                                app.session_selected = (app.session_selected + 8)
                                    .min(app.session_list.len().saturating_sub(1))
                            }
                            KeyCode::Home => app.session_selected = 0,
                            KeyCode::End => {
                                app.session_selected = app.session_list.len().saturating_sub(1)
                            }
                            KeyCode::Enter => app.load_selected_session(),
                            _ => {}
                        }
                    } else if app.model_picker {
                        match key.code {
                            KeyCode::Esc => {
                                app.model_picker = false;
                                app.status = "Model selection closed".into();
                            }
                            KeyCode::Up => {
                                app.model_selected = app.model_selected.saturating_sub(1)
                            }
                            KeyCode::Down => {
                                app.model_selected =
                                    (app.model_selected + 1).min(app.models.len().saturating_sub(1))
                            }
                            KeyCode::PageUp => {
                                app.model_selected = app.model_selected.saturating_sub(8)
                            }
                            KeyCode::PageDown => {
                                app.model_selected =
                                    (app.model_selected + 8).min(app.models.len().saturating_sub(1))
                            }
                            KeyCode::Home => app.model_selected = 0,
                            KeyCode::End => app.model_selected = app.models.len().saturating_sub(1),
                            KeyCode::Enter => app.select_model(app.model_selected),
                            KeyCode::Char('r') => {
                                app.model_picker = false;
                                app.fetch_provider_models();
                            }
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
                            KeyCode::Backspace => {
                                app.provider_key_input.pop();
                            }
                            KeyCode::Char(c) => app.provider_key_input.push(c),
                            _ => {}
                        }
                    } else if app.provider_picker {
                        match key.code {
                            KeyCode::Esc => {
                                app.provider_picker = false;
                                app.status = "Provider selection cancelled".into();
                            }
                            KeyCode::Up => {
                                app.provider_selected = app.provider_selected.saturating_sub(1)
                            }
                            KeyCode::Down => {
                                app.provider_selected =
                                    (app.provider_selected + 1).min(PROVIDERS.len() - 1)
                            }
                            KeyCode::PageUp => {
                                app.provider_selected = app.provider_selected.saturating_sub(8)
                            }
                            KeyCode::PageDown => {
                                app.provider_selected =
                                    (app.provider_selected + 8).min(PROVIDERS.len() - 1)
                            }
                            KeyCode::Home => app.provider_selected = 0,
                            KeyCode::End => app.provider_selected = PROVIDERS.len() - 1,
                            KeyCode::Enter => app.choose_provider(app.provider_selected),
                            _ => {}
                        }
                    } else if app.setup {
                        match key.code {
                            KeyCode::Esc => app.setup = false,
                            KeyCode::Tab => app.setup_field = (app.setup_field + 1) % 4,
                            KeyCode::Enter => {
                                if app.setup_field < 3 {
                                    app.setup_field += 1;
                                } else {
                                    app.save_setup();
                                }
                            }
                            KeyCode::Backspace => {
                                app.setup_values[app.setup_field].pop();
                            }
                            KeyCode::Char(c) => app.setup_values[app.setup_field].push(c),
                            _ => {}
                        }
                    } else {
                        match key.code {
                            KeyCode::Enter => app.submit(),
                            KeyCode::PageUp if app.input.starts_with('/') => {
                                app.overlay_scroll = app.overlay_scroll.saturating_sub(5)
                            }
                            KeyCode::PageDown if app.input.starts_with('/') => {
                                app.overlay_scroll = app.overlay_scroll.saturating_add(5)
                            }
                            KeyCode::PageUp => {
                                let max = ui::conversation_max_scroll(
                                    &app.messages,
                                    app.busy,
                                    &app.config.model,
                                    app.conversation_rect,
                                );
                                let current = app.conversation_scroll.unwrap_or(max);
                                app.conversation_scroll = Some(current.saturating_sub(
                                    app.conversation_rect.height.saturating_sub(3).max(1),
                                ));
                            }
                            KeyCode::PageDown => {
                                let max = ui::conversation_max_scroll(
                                    &app.messages,
                                    app.busy,
                                    &app.config.model,
                                    app.conversation_rect,
                                );
                                let current = app.conversation_scroll.unwrap_or(max);
                                let next = current.saturating_add(
                                    app.conversation_rect.height.saturating_sub(3).max(1),
                                );
                                app.conversation_scroll =
                                    if next >= max { None } else { Some(next) };
                            }
                            KeyCode::Home => app.conversation_scroll = Some(0),
                            KeyCode::End => app.conversation_scroll = None,
                            KeyCode::Esc => {
                                if app.custom_answer_mode {
                                    app.custom_answer_mode = false;
                                    app.input.clear();
                                    escape_pressed_at = None;
                                } else if escape_pressed_at.is_some_and(|previous| {
                                    previous.elapsed() <= Duration::from_millis(800)
                                }) {
                                    app.input.clear();
                                    app.should_quit = true;
                                } else {
                                    app.input.clear();
                                    escape_pressed_at = Some(Instant::now());
                                    app.status = "Press Esc again to return to the terminal".into();
                                }
                            }
                            KeyCode::Backspace => {
                                app.input.pop();
                            }
                            KeyCode::Char(c) => app.input.push(c),
                            _ => {}
                        }
                    }
                }
                Event::Mouse(mouse)
                    if matches!(
                        mouse.kind,
                        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                    ) =>
                {
                    let scroll_up = mouse.kind == MouseEventKind::ScrollUp;
                    if app.input.starts_with('/') && app.pending_question.is_none() {
                        app.overlay_scroll = if scroll_up {
                            app.overlay_scroll.saturating_sub(3)
                        } else {
                            app.overlay_scroll.saturating_add(3)
                        };
                    } else if app.automation_open && !app.automation_editing {
                        app.automation_selected = if scroll_up {
                            app.automation_selected.saturating_sub(3)
                        } else {
                            (app.automation_selected + 3)
                                .min(app.automation.blocks.len().saturating_sub(1))
                        };
                    } else if app.system_prompt_editor || app.stats_open {
                        app.overlay_scroll = if scroll_up {
                            app.overlay_scroll.saturating_sub(3)
                        } else {
                            app.overlay_scroll.saturating_add(3)
                        };
                    } else if app.session_picker {
                        app.session_selected = if scroll_up {
                            app.session_selected.saturating_sub(3)
                        } else {
                            (app.session_selected + 3).min(app.session_list.len().saturating_sub(1))
                        };
                    } else if app.project_picker {
                        app.project_selected = if scroll_up {
                            app.project_selected.saturating_sub(3)
                        } else {
                            (app.project_selected + 3).min(app.project_list.len().saturating_sub(1))
                        };
                    } else if app.model_picker {
                        app.model_selected = if scroll_up {
                            app.model_selected.saturating_sub(3)
                        } else {
                            (app.model_selected + 3).min(app.models.len().saturating_sub(1))
                        };
                    } else if app.provider_picker {
                        app.provider_selected = if scroll_up {
                            app.provider_selected.saturating_sub(3)
                        } else {
                            (app.provider_selected + 3).min(PROVIDERS.len() - 1)
                        };
                    } else {
                        let in_conversation = mouse.column >= app.conversation_rect.x
                            && mouse.column < app.conversation_rect.right()
                            && mouse.row >= app.conversation_rect.y
                            && mouse.row < app.conversation_rect.bottom();
                        if in_conversation
                            && !app.setup
                            && !app.provider_picker
                            && !app.provider_key_modal
                            && !app.model_picker
                            && !app.session_picker
                            && !app.project_picker
                            && !app.stats_open
                            && !app.system_prompt_editor
                        {
                            let max = ui::conversation_max_scroll(
                                &app.messages,
                                app.busy,
                                &app.config.model,
                                app.conversation_rect,
                            );
                            let current = app.conversation_scroll.unwrap_or(max);
                            let next = match mouse.kind {
                                MouseEventKind::ScrollUp => current.saturating_sub(3),
                                MouseEventKind::ScrollDown => current.saturating_add(3),
                                _ => current,
                            };
                            app.conversation_scroll = if next >= max { None } else { Some(next) };
                        }
                    }
                }
                Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => {
                    if app.automation_open && !app.automation_editing {
                        if let Some((_, index, is_output)) = app
                            .automation_plug_rects
                            .iter()
                            .find(|(rect, _, _)| {
                                mouse.column >= rect.x
                                    && mouse.column < rect.right()
                                    && mouse.row >= rect.y
                                    && mouse.row < rect.bottom()
                            })
                            .copied()
                        {
                            if is_output {
                                app.automation_connect_from = Some(index);
                                app.status =
                                    format!("Choose an input plug for block {}", index + 1);
                            } else if let Some(from) = app.automation_connect_from.take() {
                                if from != index && from < app.automation.blocks.len() {
                                    app.automation.blocks[from].next = Some(index);
                                    app.save_automation();
                                }
                            }
                        } else if let Some((_, index)) = app
                            .automation_block_rects
                            .iter()
                            .find(|(rect, _)| {
                                mouse.column >= rect.x
                                    && mouse.column < rect.right()
                                    && mouse.row >= rect.y
                                    && mouse.row < rect.bottom()
                            })
                            .copied()
                        {
                            let now = Instant::now();
                            let double_click =
                                app.automation_last_click
                                    .as_ref()
                                    .is_some_and(|(last, at)| {
                                        *last == index
                                            && now.duration_since(*at) <= Duration::from_millis(450)
                                    });
                            if double_click {
                                app.delete_automation_block(index);
                            } else {
                                app.automation_selected = index;
                                app.automation_last_click = Some((index, now));
                            }
                        }
                    } else if app.conversation_button_rect.width > 0
                        && mouse.column >= app.conversation_button_rect.x
                        && mouse.column < app.conversation_button_rect.right()
                        && mouse.row >= app.conversation_button_rect.y
                        && mouse.row < app.conversation_button_rect.bottom()
                    {
                        app.open_session_picker();
                    } else if app.pending_question.is_some() {
                        if let Some(index) = app.question_row_rects.iter().position(|r| {
                            mouse.column >= r.x
                                && mouse.column < r.right()
                                && mouse.row >= r.y
                                && mouse.row < r.bottom()
                        }) {
                            let option_count =
                                app.pending_question.as_ref().map_or(0, |q| q.options.len());
                            if index < option_count {
                                app.input = (index + 1).to_string();
                                app.submit();
                            } else {
                                app.custom_answer_mode = true;
                                app.input.clear();
                                app.status = "Enter your own answer".into();
                            }
                        }
                    } else if app.model_picker {
                        if let Some(index) = app.model_row_rects.iter().position(|r| {
                            mouse.column >= r.x
                                && mouse.column < r.right()
                                && mouse.row >= r.y
                                && mouse.row < r.bottom()
                        }) {
                            let visible = app.model_row_rects.len();
                            let start =
                                app.model_selected.saturating_sub(visible.saturating_sub(1));
                            app.select_model(start + index);
                        }
                    } else if app.provider_picker {
                        if let Some((_, index)) = app.provider_row_rects.iter().find(|(r, _)| {
                            mouse.column >= r.x
                                && mouse.column < r.right()
                                && mouse.row >= r.y
                                && mouse.row < r.bottom()
                        }) {
                            app.choose_provider(*index);
                        }
                    }
                }
                _ => {}
            }
        }
    };
    app.persist_current_session();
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
            assert!(!PROVIDERS[..index]
                .iter()
                .any(|other| other.name == provider.name));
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
    fn user_and_assistant_messages_are_rendered_in_conversation_lines() {
        let messages = vec![
            Message::new("user", "hello".into()),
            Message::new("assistant", "**API response** text".into()),
        ];
        let rendered = conversation_lines(&messages, false, "gpt-test");
        let text = rendered
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("You"));
        assert!(text.contains("hello"));
        assert!(text.contains("Ask gpt-test to do anything"));
        assert!(text.contains("API response"));
    }

    #[test]
    fn conversation_shows_waiting_placeholder_while_api_is_pending() {
        let rendered = conversation_lines(&[], true, "gpt-test");
        let text = rendered
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Waiting for the API response"));
    }
}
