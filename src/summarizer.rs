use llama_cpp::{standard_sampler::StandardSampler, LlamaModel, LlamaParams, SessionParams};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const MODEL_URL: &str = "https://huggingface.co/bartowski/Qwen2.5-0.5B-Instruct-GGUF/resolve/main/Qwen2.5-0.5B-Instruct-Q4_K_M.gguf";
const MODEL_SHA256: &str = "6eb923e7d26e9cea28811e1a8e852009b21242fb157b26149d3b188f3a8c8653";
const MODEL_FILE: &str = "Qwen2.5-0.5B-Instruct-Q4_K_M.gguf";
const MEMORY_LIMIT_CHARS: usize = 6_000;
const COMPACT_AT_CHARS: usize = 4_800;
const MAX_INPUT_CHARS: usize = 5_000;

static MODEL: OnceLock<Mutex<Option<LlamaModel>>> = OnceLock::new();

fn root() -> PathBuf {
    crate::storage::summarizer_dir()
}

fn model_path() -> PathBuf {
    root().join("model").join(MODEL_FILE)
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Run at startup. The model and memory stay outside the Git checkout.
pub(crate) fn initialize() -> Result<(), String> {
    let base = root();
    let model_dir = base.join("model");
    fs::create_dir_all(&model_dir)
        .map_err(|e| format!("Cannot create {}: {e}", model_dir.display()))?;

    let instructions = base.join("instructions.md");
    if !instructions.exists() {
        fs::write(&instructions, DEFAULT_INSTRUCTIONS)
            .map_err(|e| format!("Cannot create summarizer instructions: {e}"))?;
    }
    let memory = base.join("summarizer.md");
    if !memory.exists() {
        fs::write(&memory, DEFAULT_MEMORY)
            .map_err(|e| format!("Cannot create summarizer memory: {e}"))?;
    }

    let target = model_path();
    if target.exists() {
        if sha256_file(&target).is_ok_and(|hash| hash == MODEL_SHA256) {
            return ensure_backend_loaded();
        }
        fs::remove_file(&target)
            .map_err(|e| format!("Cannot replace invalid summarizer model: {e}"))?;
    }

    eprintln!("LazyAgent: downloading Qwen2.5-0.5B summarizer (about 398 MB)...");
    let partial = target.with_extension("gguf.part");
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(900))
        .build()
        .map_err(|e| format!("Cannot create model download client: {e}"))?;
    let mut response = client
        .get(MODEL_URL)
        .send()
        .map_err(|e| format!("Summarizer model download failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Summarizer model download failed: {e}"))?;
    let mut file = File::create(&partial).map_err(|e| format!("Cannot create model file: {e}"))?;
    io::copy(&mut response, &mut file)
        .map_err(|e| format!("Summarizer model download was interrupted: {e}"))?;
    file.flush()
        .map_err(|e| format!("Cannot flush model file: {e}"))?;
    drop(file);

    let hash = sha256_file(&partial).map_err(|e| format!("Cannot verify downloaded model: {e}"))?;
    if hash != MODEL_SHA256 {
        let _ = fs::remove_file(&partial);
        return Err("Downloaded summarizer model failed SHA-256 verification.".into());
    }
    fs::rename(&partial, &target).map_err(|e| format!("Cannot install summarizer model: {e}"))?;
    eprintln!("LazyAgent: summarizer model installed.");
    ensure_backend_loaded()
}

/// Verify the llama.cpp backend bundled into this LazyAgent build and load
/// the local model before the interactive application starts.
fn ensure_backend_loaded() -> Result<(), String> {
    let lock = MODEL.get_or_init(|| Mutex::new(None));
    let mut guard = lock
        .lock()
        .map_err(|_| "llama.cpp backend lock was poisoned".to_string())?;
    if guard.is_none() {
        let model = LlamaModel::load_from_file(&model_path(), LlamaParams::default())
            .map_err(|e| format!("llama.cpp backend/model initialization failed: {e:?}"))?;
        *guard = Some(model);
    }
    Ok(())
}

/// Read the last completed memory to inject into the next main-agent request.
pub(crate) fn load_memory() -> Result<String, String> {
    fs::read_to_string(root().join("summarizer.md"))
        .map_err(|e| format!("Cannot read summarizer memory: {e}"))
}

/// Generate a short conversation title with the bundled local model.
pub(crate) fn generate_session_title(history: &[(String, String)]) -> Result<String, String> {
    let mut context = String::new();
    for (role, content) in history
        .iter()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let excerpt: String = content.chars().take(700).collect();
        context.push_str(&format!("\n{role}: {excerpt}"));
    }
    let prompt = format!(
        "You name saved software-assistant conversations. Give one concise title of 3 to 7 words. Describe the actual topic or task, not that it is a conversation. No quotes, markdown, numbering, or explanation.\n\nConversation:\n{context}\n\nTitle:"
    );
    let lock = MODEL.get_or_init(|| Mutex::new(None));
    let mut guard = lock
        .lock()
        .map_err(|_| "Local title model lock was poisoned".to_string())?;
    if guard.is_none() {
        let model = LlamaModel::load_from_file(&model_path(), LlamaParams::default())
            .map_err(|e| format!("Cannot load local title model: {e:?}"))?;
        *guard = Some(model);
    }
    let model = guard.as_ref().expect("model initialized");
    let mut session = model
        .create_session(SessionParams::default())
        .map_err(|e| format!("Cannot create title session: {e:?}"))?;
    session
        .advance_context(prompt.as_bytes())
        .map_err(|e| format!("Title prompt failed: {e:?}"))?;
    let completion = session
        .start_completing_with(StandardSampler::default(), 48)
        .map_err(|e| format!("Title generation failed: {e:?}"))?;
    let title = completion
        .into_strings()
        .collect::<String>()
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .trim_matches('"')
        .to_string();
    if title.is_empty() {
        return Err("Local model returned an empty session title.".into());
    }
    Ok(title.chars().take(64).collect())
}

/// Generate a complete replacement memory from previous memory and recent work.
pub(crate) fn update_memory(history: &[(String, String)]) -> Result<String, String> {
    let base = root();
    let instructions = fs::read_to_string(base.join("instructions.md"))
        .map_err(|e| format!("Cannot read summarizer instructions: {e}"))?;
    let memory_path = base.join("summarizer.md");
    let previous = fs::read_to_string(&memory_path).unwrap_or_default();
    let mut recent = String::new();
    for (role, content) in history
        .iter()
        .rev()
        .take(12)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let excerpt: String = content.chars().take(350).collect();
        recent.push_str(&format!("\n[{role}] {excerpt}\n"));
    }
    let prompt = format!(
        "<|im_start|>system\n{instructions}\n<|im_end|>\n<|im_start|>user\n         EXISTING MEMORY:\n{previous}\n\nRECENT CONVERSATION AND WORK:\n{recent}\n\n         Produce the complete replacement memory in Markdown. Keep it under {MEMORY_LIMIT_CHARS} characters.          {} Do not include commentary outside the Markdown memory.\n<|im_end|>\n<|im_start|>assistant\n",
        if previous.chars().count() >= COMPACT_AT_CHARS {
            "The old memory is near its limit: aggressively compress it, preserving durable decisions, current task, unfinished work, relevant files, and blockers."
        } else {
            "Update the memory with new facts and remove stale or redundant details."
        }
    );
    let prompt: String = prompt.chars().take(MAX_INPUT_CHARS + 4_000).collect();

    let lock = MODEL.get_or_init(|| Mutex::new(None));
    let mut guard = lock
        .lock()
        .map_err(|_| "Summarizer model lock was poisoned".to_string())?;
    if guard.is_none() {
        let model = LlamaModel::load_from_file(&model_path(), LlamaParams::default())
            .map_err(|e| format!("Cannot load local summarizer model: {e:?}"))?;
        *guard = Some(model);
    }
    let model = guard.as_ref().expect("model initialized");
    let mut session = model
        .create_session(SessionParams::default())
        .map_err(|e| format!("Cannot create summarizer session: {e:?}"))?;
    session
        .advance_context(prompt.as_bytes())
        .map_err(|e| format!("Summarizer prompt failed: {e:?}"))?;
    let completion = session
        .start_completing_with(StandardSampler::default(), 512)
        .map_err(|e| format!("Summarizer generation failed: {e:?}"))?;
    let mut summary = completion
        .into_strings()
        .collect::<String>()
        .trim()
        .to_string();
    if summary.is_empty() {
        return Err("Summarizer returned empty memory; previous memory was preserved.".into());
    }
    if summary.chars().count() > MEMORY_LIMIT_CHARS {
        summary = summary.chars().take(MEMORY_LIMIT_CHARS).collect();
        if let Some(last_break) = summary.rfind('\n') {
            summary.truncate(last_break);
        }
    }

    let temporary = memory_path.with_extension("md.tmp");
    fs::write(&temporary, format!("{summary}\n"))
        .map_err(|e| format!("Cannot write replacement memory: {e}"))?;
    fs::rename(&temporary, &memory_path)
        .map_err(|e| format!("Cannot replace summarizer memory: {e}"))?;
    Ok(summary)
}

const DEFAULT_INSTRUCTIONS: &str = include_str!("../summarizer/instructions.md");
const DEFAULT_MEMORY: &str = include_str!("../summarizer/summarizer.md");
