use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame,
};
use serde::{Deserialize, Serialize};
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
            provider: "OpenAI".into(),
            base_url: "https://api.openai.com/v1".into(),
            model: "gpt-4o-mini".into(),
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
struct Reply { result: Result<(String, u64, u64), String> }

struct App {
    config: Config,
    messages: Vec<Message>,
    input: String,
    setup: bool,
    setup_field: usize,
    setup_values: [String; 4],
    busy: bool,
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
        Self { config, messages: vec![], input: String::new(), setup, setup_field: 0,
            setup_values, busy: false, status: "Ready".into(), tokens: 0, cached: 0,
            tx, rx, tick: 0, should_quit: false }
    }
    fn submit(&mut self) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.busy { return; }
        self.input.clear();
        if text == "/quit" || text == "/exit" { self.should_quit = true; return; }
        if text == "/clear" { self.messages.clear(); self.status = "Conversation cleared".into(); return; }
        if text == "/help" {
            self.messages.push(Message { role: "assistant".into(), content:
                "Commands: /setup, /clear, /help, /quit".into() });
            return;
        }
        if text == "/setup" { self.setup = true; self.setup_field = 0; return; }
        self.messages.push(Message { role: "user".into(), content: text.clone() });
        if self.config.api_key.is_empty() {
            self.messages.push(Message { role: "assistant".into(), content:
                "No API key configured. Run /setup to connect a provider.".into() });
            return;
        }
        self.busy = true;
        self.status = "Thinking".into();
        let config = self.config.clone();
        let history: Vec<(String, String)> = self.messages.iter()
            .map(|m| (m.role.clone(), m.content.clone())).collect();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = send_chat(&config, &history);
            let _ = tx.send(Reply { result });
        });
    }
    fn poll_reply(&mut self) {
        if let Ok(reply) = self.rx.try_recv() {
            self.busy = false;
            match reply.result {
                Ok((answer, tokens, cached)) => {
                    self.tokens += tokens;
                    self.cached += cached;
                    self.messages.push(Message { role: "assistant".into(), content: answer });
                    self.status = "Ready".into();
                }
                Err(error) => {
                    self.messages.push(Message { role: "assistant".into(), content: format!("Request failed: {error}") });
                    self.status = "Request failed".into();
                }
            }
        }
    }
    fn save_setup(&mut self) {
        self.config.provider = self.setup_values[0].trim().to_string();
        self.config.base_url = self.setup_values[1].trim().trim_end_matches('/').to_string();
        self.config.model = self.setup_values[2].trim().to_string();
        self.config.api_key = self.setup_values[3].trim().to_string();
        if self.config.provider.is_empty() { self.config.provider = "Custom".into(); }
        if self.config.base_url.is_empty() { self.config.base_url = "https://api.openai.com/v1".into(); }
        if self.config.model.is_empty() { self.config.model = "gpt-4o-mini".into(); }
        match save_config(&self.config) {
            Ok(()) => { self.setup = false; self.status = "Provider configured".into(); }
            Err(e) => self.status = format!("Could not save config: {e}"),
        }
    }
}
fn send_chat(config: &Config, history: &[(String, String)]) -> Result<(String, u64, u64), String> {
    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let messages: Vec<serde_json::Value> = history.iter()
        .map(|(role, content)| serde_json::json!({"role": role, "content": content})).collect();
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(180)).build().map_err(|e| e.to_string())?;
    let response = client.post(url).bearer_auth(&config.api_key)
        .json(&serde_json::json!({"model": config.model, "messages": messages, "stream": false}))
        .send().map_err(|e| e.to_string())?;
    let status = response.status();
    let body: serde_json::Value = response.json().map_err(|e| format!("Invalid response ({status}): {e}"))?;
    if !status.is_success() {
        return Err(body["error"]["message"].as_str().unwrap_or("Provider returned an error").to_string());
    }
    let answer = body["choices"][0]["message"]["content"].as_str()
        .ok_or("Provider response did not contain message content")?.to_string();
    let tokens = body["usage"]["total_tokens"].as_u64().unwrap_or(0);
    let cached = body["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
    Ok((answer, tokens, cached))
}

fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(9),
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
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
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
        Paragraph::new("A quiet place for your AI.")
            .style(Style::default().fg(Color::DarkGray)),
        brand[1],
    );

    let state = if app.busy { "BUNNY IS WORKING" } else { "BUNNY IS RELAXING" };
    let detail = if app.busy { "Your request is being processed." } else { "Waiting for your next message." };
    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(Span::styled(state, Style::default().fg(Color::Gray).add_modifier(Modifier::BOLD))),
            Line::from(Span::styled(detail, Style::default().fg(Color::DarkGray))),
        ])),
        brand[2],
    );

    let room = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1), Constraint::Min(1)])
        .split(columns[1]);

    let progress_title = if app.busy {
        "Working · completion estimate unavailable"
    } else {
        "Waiting for a request"
    };
    frame.render_widget(
        Paragraph::new(progress_title).style(Style::default().fg(Color::DarkGray)),
        room[0],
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
        room[1],
    );

    let scene: Vec<String> = if app.busy {
        vec![
            "  /\\    /\\      .--------.".to_string(),
            " /  \\__/  \\     | LAPTOP |".to_string(),
            "|   o    o   |     '--------'".to_string(),
            "|     ᴗ      |        ||".to_string(),
            " \\_________/        ||".to_string(),
        ]
    } else {
        let step = app.tick % 8;
        let offset = if step < 4 { step } else { 7 - step };
        let pad = " ".repeat(offset);
        vec![
            format!("{}  /\\    /\\      .--------.", pad),
            format!("{} /  \\__/  \\     | LAPTOP |", pad),
            format!("{}|   o    o   |     '--------'", pad),
            format!("{}|     ᴗ      |        ||", pad),
            format!("{} \\_________/        ||", pad),
        ]
    };
    let scene_text = Text::from(
        scene.into_iter()
            .map(|line| Line::from(Span::styled(line, Style::default().fg(Color::White))))
            .collect::<Vec<_>>(),
    );
    frame.render_widget(
        Paragraph::new(scene_text)
            .block(Block::default().borders(Borders::LEFT).border_style(Style::default().fg(Color::DarkGray)).title(" bunny room ")),
        columns[1],
    );
}

fn draw_conversation(frame: &mut Frame, area: Rect, app: &App) {
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(78), Constraint::Percentage(22)]).split(area);
    let lines: Vec<Line> = if app.messages.is_empty() {
        vec![Line::from(Span::styled("Start a conversation by typing below.", Style::default().fg(Color::DarkGray)))]
    } else {
        app.messages.iter().flat_map(|m| {
            let name = if m.role == "user" { "You" } else { "lazy cli" };
            std::iter::once(Line::from(Span::styled(name, Style::default().add_modifier(Modifier::BOLD))))
                .chain(m.content.lines().map(|s| Line::from(s.to_string())))
                .chain(std::iter::once(Line::from("")))
        }).collect()
    };
    let visible_height = cols[0].height.saturating_sub(2) as usize;
    let scroll = lines.len().saturating_sub(visible_height) as u16;
    let chat = Paragraph::new(Text::from(lines))
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0))
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)).title(" conversation "));
    frame.render_widget(chat, cols[0]);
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
fn draw_input(frame: &mut Frame, area: Rect, app: &App) {
    let value = if app.setup { &app.setup_values[app.setup_field] } else { &app.input };
    let title = if app.setup { " provider setup " } else { " message " };
    let provider = format!("{} · {}", app.config.provider, app.config.model);
    let mut lines = Vec::new();

    if app.setup {
        let shown = if app.setup_field == 3 { "*".repeat(value.len()) } else { value.clone() };
        lines.push(Line::from(shown));
        lines.push(Line::from(Span::styled(
            "Tab: next field   Enter: next/save   Esc: cancel",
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
        lines.push(Line::from(Span::styled(
            provider,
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
    let result = loop {
        app.tick = app.tick.wrapping_add(1);
        app.poll_reply();
        terminal.draw(|f| draw(f, app))?;
        if app.should_quit { break Ok(()); }
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == event::KeyEventKind::Press {
                    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                        app.should_quit = true;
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
                    } else {
                        match key.code {
                            KeyCode::Enter => app.submit(),
                            KeyCode::Backspace => { app.input.pop(); }
                            KeyCode::Char(c) => app.input.push(c),
                            _ => {}
                        }
                    }
                }
            }
        }
    };
    ratatui::restore();
    result
}
