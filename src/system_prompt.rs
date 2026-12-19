use std::{fs, path::PathBuf};

/// The single user-editable system prompt, loaded from the launch directory.
pub(crate) fn prompt_path() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join("systemprompt.md")
}

/// Load the main system prompt. Missing or empty files are reported explicitly.
pub(crate) fn load_prompt() -> Result<String, String> {
    let path = prompt_path();
    let prompt = fs::read_to_string(&path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if prompt.trim().is_empty() { return Err(format!("{} is empty.", path.display())); }
    Ok(prompt)
}
