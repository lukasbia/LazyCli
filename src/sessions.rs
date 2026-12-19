use crate::Message;
use std::{fs, io, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

#[derive(Clone)]
pub(crate) struct SessionData {
    pub(crate) title: String,
    pub(crate) updated_at: u128,
    pub(crate) messages: Vec<Message>,
}

#[derive(Clone)]
pub(crate) struct SessionEntry {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) updated_at: u128,
}

pub(crate) fn archive_root() -> PathBuf {
    dirs::data_local_dir().or_else(dirs::data_dir).unwrap_or_else(|| PathBuf::from("."))
        .join("lazyagent conversation").join("conversation pack")
}

fn safe_name(value: &str) -> String {
    let cleaned = value.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else if c.is_whitespace() { '-' } else { '_' })
        .collect::<String>();
    let cleaned = cleaned.trim_matches('-').trim_matches('_');
    if cleaned.is_empty() { "Conversation".into() } else { cleaned.chars().take(56).collect() }
}

fn transcript(messages: &[Message]) -> String {
    let mut output = String::from("# Conversation\n");
    for message in messages.iter().filter(|m| m.role == "user" || m.role == "assistant") {
        let label = if message.role == "user" { "User" } else { "LazyAgent" };
        output.push_str(&format!("\n## {label}\n\n{}\n", message.content));
    }
    output
}

fn parse_transcript(raw: &str) -> Vec<Message> {
    let mut messages = Vec::new();
    let mut role: Option<&str> = None;
    let mut content = Vec::new();
    for line in raw.lines() {
        if line == "## User" || line == "## LazyAgent" {
            if let Some(previous) = role.take() {
                messages.push(Message { role: previous.into(), content: content.join("\n").trim().to_string() });
            }
            role = Some(if line == "## User" { "user" } else { "assistant" });
            content.clear();
        } else if role.is_some() {
            content.push(line.to_string());
        }
    }
    if let Some(previous) = role {
        messages.push(Message { role: previous.into(), content: content.join("\n").trim().to_string() });
    }
    messages
}

pub(crate) fn list_sessions() -> Vec<SessionEntry> {
    let root = archive_root();
    let mut entries = fs::read_dir(root).ok().into_iter().flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().ok().is_some_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let path = entry.path();
            let transcript_path = path.join("conversation.md");
            let metadata = fs::metadata(&transcript_path).ok()?;
            fs::read_to_string(&transcript_path).ok()?;
            let title = entry.file_name().to_string_lossy().to_string();
            let updated_at = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis();
            let title = title.splitn(2, "--").last().unwrap_or(&title).replace('-', " ");
            Some(SessionEntry { path, title, updated_at })
        }).collect::<Vec<_>>();
    entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    entries
}

pub(crate) fn save_current(directory: &Path, messages: &[Message]) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    fs::write(directory.join("conversation.md"), transcript(messages))
}

pub(crate) fn save_session(title: &str, messages: &[Message]) -> io::Result<PathBuf> {
    let root = archive_root();
    fs::create_dir_all(&root)?;
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let directory = root.join(format!("{timestamp}--{}", safe_name(title)));
    fs::create_dir_all(&directory)?;
    fs::write(directory.join("conversation.md"), transcript(messages))?;
    Ok(directory)
}

pub(crate) fn load_session(path: &Path) -> io::Result<SessionData> {
    let transcript_path = if path.is_dir() { path.join("conversation.md") } else { path.to_path_buf() };
    let raw = fs::read_to_string(transcript_path)?;
    let messages = parse_transcript(&raw);
    let title = messages.iter().find(|m| m.role == "user").map(|m| m.content.chars().take(56).collect())
        .unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().to_string());
    let updated_at = fs::metadata(path).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or_default();
    Ok(SessionData { title, updated_at, messages })
}

fn registry_path() -> PathBuf {
    dirs::data_local_dir().or_else(dirs::config_dir).unwrap_or_else(|| PathBuf::from("."))
        .join("lazy-cli").join("projects.json")
}

pub(crate) fn list_projects() -> Vec<PathBuf> {
    fs::read_to_string(registry_path()).ok()
        .and_then(|raw| serde_json::from_str::<Vec<PathBuf>>(&raw).ok())
        .unwrap_or_default()
}

pub(crate) fn register_project(path: &Path) -> io::Result<()> {
    let mut projects = list_projects();
    if !projects.iter().any(|entry| entry == path) { projects.push(path.to_path_buf()); }
    let registry = registry_path();
    if let Some(parent) = registry.parent() { fs::create_dir_all(parent)?; }
    fs::write(registry, serde_json::to_vec_pretty(&projects).map_err(io::Error::other)?)
}

pub(crate) fn create_project(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    register_project(path)
}
