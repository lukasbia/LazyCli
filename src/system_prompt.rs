use std::{fs, path::PathBuf};

use crate::Mode;

/// Prompt files live in the directory from which Lazy CLI is launched.
pub(crate) fn mode_prompt_path(mode: Mode) -> PathBuf {
    let filename = match mode {
        Mode::Plan => "planpromt.md",
        Mode::Build => "buildpromt.md",
    };
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(filename)
}

/// Load the active mode's prompt. Missing prompt files are reported instead of silently
/// falling back to a different prompt.
pub(crate) fn load_mode_prompt(mode: Mode) -> Result<String, String> {
    let path = mode_prompt_path(mode);
    let prompt = fs::read_to_string(&path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if prompt.trim().is_empty() {
        return Err(format!("{} is empty.", path.display()));
    }
    Ok(prompt)
}
