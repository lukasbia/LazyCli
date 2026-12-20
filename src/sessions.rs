use crate::Message;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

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
    crate::storage::conversations_dir()
}

fn safe_name(value: &str) -> String {
    let cleaned = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_whitespace() {
                '-'
            } else {
                '_'
            }
        })
        .collect::<String>();
    let cleaned = cleaned.trim_matches('-').trim_matches('_');
    if cleaned.is_empty() {
        "Conversation".into()
    } else {
        cleaned.chars().take(56).collect()
    }
}

fn transcript(messages: &[Message]) -> String {
    let mut output = String::from("# Conversation\n");
    for message in messages
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
    {
        let label = if message.role == "user" {
            "User"
        } else {
            "FreeCli"
        };
        output.push_str(&format!("\n## {label}\n\n{}\n", message.content));
    }
    output
}

fn parse_transcript(raw: &str) -> Vec<Message> {
    let mut messages = Vec::new();
    let mut role: Option<&str> = None;
    let mut content = Vec::new();
    for line in raw.lines() {
        if line == "## User" || line == "## FreeCli" || line == "## LazyAgent" {
            if let Some(previous) = role.take() {
                messages.push(Message {
                    role: previous.into(),
                    content: content.join("\n").trim().to_string(),
                    duration_ms: 0,
                    tokens: 0,
                    completed_at: String::new(),
                });
            }
            role = Some(if line == "## User" {
                "user"
            } else {
                "assistant"
            });
            content.clear();
        } else if role.is_some() {
            content.push(line.to_string());
        }
    }
    if let Some(previous) = role {
        messages.push(Message {
            role: previous.into(),
            content: content.join("\n").trim().to_string(),
            duration_ms: 0,
            tokens: 0,
            completed_at: String::new(),
        });
    }
    messages
}

pub(crate) fn list_sessions() -> Vec<SessionEntry> {
    let root = archive_root();
    let mut entries = fs::read_dir(root)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().ok().is_some_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let path = entry.path();
            let transcript_path = path.join("conversation.md");
            let metadata = fs::metadata(&transcript_path).ok()?;
            fs::read_to_string(&transcript_path).ok()?;
            let folder_title = entry.file_name().to_string_lossy().to_string();
            let title = fs::read_to_string(path.join("title.txt"))
                .ok()
                .filter(|value| !value.trim().is_empty() && value.trim() != "Naming session...")
                .unwrap_or_else(|| {
                    folder_title
                        .splitn(2, "--")
                        .last()
                        .unwrap_or(&folder_title)
                        .replace('-', " ")
                });
            let updated_at = metadata
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_millis();
            Some(SessionEntry {
                path,
                title,
                updated_at,
            })
        })
        .collect::<Vec<_>>();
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
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let directory = root.join(format!("{timestamp}--{}", safe_name(title)));
    fs::create_dir_all(&directory)?;
    fs::write(directory.join("conversation.md"), transcript(messages))?;
    fs::write(directory.join("title.txt"), "Naming session...")?;
    Ok(directory)
}

pub(crate) fn load_session(path: &Path) -> io::Result<SessionData> {
    let transcript_path = if path.is_dir() {
        path.join("conversation.md")
    } else {
        path.to_path_buf()
    };
    let raw = fs::read_to_string(transcript_path)?;
    let messages = parse_transcript(&raw);
    let title = if path.is_dir() {
        fs::read_to_string(path.join("title.txt"))
            .ok()
            .filter(|value| !value.trim().is_empty())
    } else {
        None
    }
    .unwrap_or_else(|| {
        messages
            .iter()
            .find(|m| m.role == "user")
            .map(|m| m.content.chars().take(56).collect())
            .unwrap_or_else(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            })
    });
    let updated_at = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or_default();
    Ok(SessionData {
        title,
        updated_at,
        messages,
    })
}

/// Return a compact, numbered list the agent can use to select an archived session.
pub(crate) fn sessions_for_agent() -> String {
    let entries = list_sessions();
    if entries.is_empty() {
        return "No saved conversations are available.".into();
    }
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            format!(
                "{}. {} (updated {})",
                index + 1,
                entry.title,
                entry.updated_at
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Read one archived conversation by its 1-based position in the current session list.
pub(crate) fn read_session_for_agent(index: usize) -> Result<String, String> {
    if index == 0 {
        return Err("Session indexes start at 1. Call list_sessions first.".into());
    }
    let entries = list_sessions();
    let entry = entries.get(index.saturating_sub(1)).ok_or_else(|| {
        format!("No saved conversation exists at index {index}. Call list_sessions first.")
    })?;
    let data =
        load_session(&entry.path).map_err(|error| format!("Could not read session: {error}"))?;
    let mut output = format!("# {}\n\n", entry.title);
    for message in data.messages {
        let role = if message.role == "user" {
            "User"
        } else {
            "FreeCli"
        };
        let remaining = 18_000usize.saturating_sub(output.chars().count());
        if remaining == 0 {
            output.push_str("\n[Transcript truncated.]");
            break;
        }
        let excerpt: String = message
            .content
            .chars()
            .take(remaining.saturating_sub(16))
            .collect();
        let truncated = excerpt.chars().count() < message.content.chars().count();
        output.push_str(&format!("## {role}\n{excerpt}\n\n"));
        if truncated {
            output.push_str("[Transcript truncated.]");
            break;
        }
    }
    Ok(output)
}

/// Store the local model-generated title without changing the archive directory.
pub(crate) fn set_title(directory: &Path, title: &str) -> io::Result<()> {
    let cleaned = title
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .trim_matches('"');
    let cleaned = cleaned
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect::<String>();
    if cleaned.is_empty() {
        return Ok(());
    }
    fs::write(directory.join("title.txt"), cleaned)
}

/// A newly created session is pending its first local-model title.
pub(crate) fn needs_title(directory: &Path) -> bool {
    fs::read_to_string(directory.join("title.txt"))
        .is_ok_and(|title| title.trim() == "Naming session...")
}

fn registry_path() -> PathBuf {
    crate::storage::projects_path()
}

pub(crate) fn list_projects() -> Vec<PathBuf> {
    fs::read_to_string(registry_path())
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<PathBuf>>(&raw).ok())
        .unwrap_or_default()
}

pub(crate) fn register_project(path: &Path) -> io::Result<()> {
    let mut projects = list_projects();
    if !projects.iter().any(|entry| entry == path) {
        projects.push(path.to_path_buf());
    }
    let registry = registry_path();
    if let Some(parent) = registry.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        registry,
        serde_json::to_vec_pretty(&projects).map_err(io::Error::other)?,
    )
}

pub(crate) fn create_project(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    register_project(path)
}
