use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Persistent user data, separate from the executable and source checkout.
/// Windows: %LOCALAPPDATA%\\FreeCli; macOS/Linux: platform data directory/FreeCli.
pub(crate) fn root() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::data_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("FreeCli")
}
pub(crate) fn config_path() -> PathBuf {
    root().join("config.toml")
}
pub(crate) fn usage_path() -> PathBuf {
    root().join("usage.json")
}
pub(crate) fn projects_path() -> PathBuf {
    root().join("projects.json")
}
pub(crate) fn summarizer_dir() -> PathBuf {
    root().join("summarizer")
}
pub(crate) fn conversations_dir() -> PathBuf {
    root()
        .join("lazyagent conversation")
        .join("conversation pack")
}
pub(crate) fn system_prompt_path() -> PathBuf {
    root().join("systemprompt.md")
}

fn copy_file_if_missing(source: &Path, target: &Path) -> io::Result<()> {
    if !target.exists() && source.is_file() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, target)?;
    }
    Ok(())
}
fn copy_dir_if_missing(source: &Path, target: &Path) -> io::Result<()> {
    if !source.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_if_missing(&from, &to)?;
        } else if entry.file_type()?.is_file() && !to.exists() {
            fs::copy(from, to)?;
        }
    }
    Ok(())
}

/// Migrate legacy data by copying it; old files are deliberately never deleted.
pub(crate) fn initialize() -> io::Result<()> {
    let base = root();
    fs::create_dir_all(&base)?;
    // Preserve all existing LazyAgent data when upgrading to FreeCli.
    if let Some(local) = dirs::data_local_dir() {
        let legacy = local.join("LazyAgent");
        if legacy != base {
            copy_dir_if_missing(&legacy, &base)?;
        }
    }
    if let Some(data) = dirs::data_dir() {
        let legacy = data.join("LazyAgent");
        if legacy != base { copy_dir_if_missing(&legacy, &base)?; }
    }
    if let Some(config) = dirs::config_dir() {
        let legacy = config.join("lazy-cli");
        copy_file_if_missing(&legacy.join("config.toml"), &config_path())?;
    }
    if let Some(local) = dirs::data_local_dir() {
        let legacy = local.join("lazy-cli");
        copy_file_if_missing(&legacy.join("usage.json"), &usage_path())?;
        copy_file_if_missing(&legacy.join("projects.json"), &projects_path())?;
        copy_dir_if_missing(&legacy.join("summarizer"), &summarizer_dir())?;
        copy_dir_if_missing(
            &local.join("lazyagent conversation"),
            &base.join("lazyagent conversation"),
        )?;
    }
    if let Some(data) = dirs::data_dir() {
        let legacy = data.join("lazy-cli");
        copy_file_if_missing(&legacy.join("usage.json"), &usage_path())?;
        copy_file_if_missing(&legacy.join("projects.json"), &projects_path())?;
        copy_dir_if_missing(&legacy.join("summarizer"), &summarizer_dir())?;
        copy_dir_if_missing(
            &data.join("lazyagent conversation"),
            &base.join("lazyagent conversation"),
        )?;
    }
    let legacy_prompt = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("systemprompt.md");
    copy_file_if_missing(&legacy_prompt, &system_prompt_path())?;

    // Refresh installations that still have the previous bundled default prompt.
    // If the user edited their prompt, its contents differ and are preserved.
    const PREVIOUS_DEFAULT_SHA256: &str =
        "e051ae9cffe117cf8266ca36ca176f089c6247f872beb7ef39ef29ac8a5ef3d1";
    let prompt_path = system_prompt_path();
    if let Ok(existing) = fs::read(&prompt_path) {
        let existing_hash = format!("{:x}", Sha256::digest(&existing));
        if existing_hash == PREVIOUS_DEFAULT_SHA256 {
            fs::write(&prompt_path, include_str!("../systemprompt.md"))?;
        }
    }
    Ok(())
}
