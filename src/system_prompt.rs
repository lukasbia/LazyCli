use std::{fs, path::PathBuf};

/// Project instructions are stored beside the directory where Lazy CLI is launched.
pub fn project_prompt_path() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("systemprompt.md")
}

/// Read the project prompt for each request so edits take effect without restarting.
pub fn load_project_prompt() -> String {
    fs::read_to_string(project_prompt_path()).unwrap_or_default()
}
