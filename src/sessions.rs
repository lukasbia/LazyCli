use crate::Message;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

#[derive(Clone, Serialize, Deserialize)]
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
    if !projects.iter().any(|entry| entry == path) {
        projects.push(path.to_path_buf());
    }
    let registry = registry_path();
    if let Some(parent) = registry.parent() { fs::create_dir_all(parent)?; }
    fs::write(registry, serde_json::to_vec_pretty(&projects).unwrap_or_default())
}

pub(crate) fn create_project(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path.join(".lazy-cli").join("sessions"))?;
    register_project(path)
}

pub(crate) fn list_sessions(project: &Path) -> Vec<SessionEntry> {
    let directory = project.join(".lazy-cli").join("sessions");
    let mut entries = fs::read_dir(directory).ok().into_iter().flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| {
            let raw = fs::read_to_string(entry.path()).ok()?;
            let data: SessionData = serde_json::from_str(&raw).ok()?;
            Some(SessionEntry { path: entry.path(), title: data.title, updated_at: data.updated_at })
        }).collect::<Vec<_>>();
    entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    entries
}

pub(crate) fn save_current(project: &Path, title: &str, messages: &[Message]) -> io::Result<()> {
    let directory = project.join(".lazy-cli").join("sessions");
    fs::create_dir_all(&directory)?;
    let updated_at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let data = SessionData { title: title.to_string(), updated_at, messages: messages.to_vec() };
    fs::write(directory.join("current.json"), serde_json::to_vec_pretty(&data).map_err(io::Error::other)?)
}

pub(crate) fn save_session(project: &Path, title: &str, messages: &[Message]) -> io::Result<PathBuf> {
    let directory = project.join(".lazy-cli").join("sessions");
    fs::create_dir_all(&directory)?;
    let updated_at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let path = directory.join(format!("session-{updated_at}.json"));
    let data = SessionData { title: title.to_string(), updated_at, messages: messages.to_vec() };
    fs::write(&path, serde_json::to_vec_pretty(&data).map_err(io::Error::other)?)?;
    Ok(path)
}

pub(crate) fn load_session(path: &Path) -> io::Result<SessionData> {
    let raw = fs::read_to_string(path)?;
    serde_json::from_str(&raw).map_err(io::Error::other)
}
