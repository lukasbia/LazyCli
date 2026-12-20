# Lazy Agent

A small AI client for the terminal, written in Rust.

## Terminal control

Press `Esc` twice while no dialog or picker is open to exit LazyAgent and return to your normal terminal. Run `lazycli` to launch the interface again (the release build includes a `lazycli` executable alongside `lazy-agent`).

## Interface

- Minimal terminal layout with a pixel-grid bunny companion
- Bunny rests while idle and animates while a request is running
- Animated thought bubble while the bunny is working
- Activity logs separate from the assistant response pane
- Conversation pane displays assistant responses
- Usage sidebar displays token totals and cached prompt tokens when the provider returns them
- Indeterminate activity bar; no fabricated progress percentage
- Provider and model shown in the message composer after configuration

## Providers

Type `/` in the message composer to display the command menu. Select a command by typing it and pressing `Enter`.

Run `/provider` to open the provider picker. Choose a provider with the arrow keys and `Enter`, or click it with the mouse. Enter only the API key in the next dialog and press `Enter` to save and activate the provider. API key input is masked. Provider endpoints are selected automatically; no Base URL entry is required. Press `Esc` to close the dialog.

Configured provider presets:
- Anthropic Claude (native Messages API)
- OpenAI
- xKiro (OpenAI-compatible gateway with live model discovery)
- OpenCode
- OpenRouter
- Google Gemini
- DeepSeek
- Mistral
- Groq
- xAI
- Together AI
- Perplexity
- Cerebras
- Fireworks AI
- SambaNova
- NVIDIA NIM
- DeepInfra
- SiliconFlow
- Novita AI
- Hyperbolic

After saving a provider key, Lazy Agent loads that provider's available chat models and opens the model picker. Use `/model` at any time to refresh the catalog or switch models (`/models` remains an alias). Catalogs use each provider's model-list API where available; Perplexity currently uses its documented Sonar chat-model catalog.

The model picker labels models by likely use:
- `Reasoning` — models whose metadata or model identifier indicates reasoning/thinking support.
- `Coding` — models identified as code-specialized or commonly coding-capable.
- `Text-only` — models whose catalog metadata explicitly reports text input and text output. Models without modality metadata are left untagged.
- `(free)` — models confirmed free by provider metadata or an explicitly free provider tier. OpenRouter and other catalogs use zero-price metadata or explicit free model names; Gemini uses a maintained free-tier model allowlist; Groq's active catalog is marked free under its free developer tier.

Capability labels are discovery hints, not benchmark guarantees. A free label does not bypass rate limits, account eligibility, provider quotas, regional restrictions, or plan requirements. Providers can change model access and pricing.

Most listed providers use the OpenAI-compatible Chat Completions API. Anthropic Claude uses its native Messages API, `x-api-key` authentication, Anthropic model discovery, and Anthropic tool-use format. The `finalize_work` tool is translated to each supported API format. Function calling depends on the selected model/provider supporting tools.

## Agent completion tool

Lazy Agent exposes a `finalize_work` function tool to the configured model. The agent calls it when a task is complete or when a blocking issue requires it to stop. Lazy Agent turns the tool arguments into a final report containing the summary, changed files, test results, build result, and remaining work. The call ends that agent turn immediately; it does not run shell commands or modify files itself. The tool is sent through the provider's OpenAI-compatible function-calling interface, so the selected model/provider must support function calling.

## Commands

- `/provider` — choose a provider and configure its API key
- `/model` — show and choose from the configured provider’s available models (`/models` is an alias)
- `/clear` — clear the visible conversation
- `/help` — show available commands
- `/quit` or `Ctrl+C` — exit

## Build

Requires a working Rust toolchain, libclang, and a C/C++ toolchain because the local GGUF summarizer uses llama.cpp bindings. The first launch downloads the Qwen2.5-0.5B-Instruct Q4_K_M model (about 398 MB) into the user's application-data directory. Later launches verify the installed model and skip the download.

```sh
cargo test --all-targets
cargo build --release
```

Run the executable:

```sh
./target/release/lazy-agent
```

## Local context summarizer

The `llama_cpp` Rust dependency builds llama.cpp from source and statically links its backend into LazyAgent during compilation; a separate llama.cpp executable or system-wide install is not required. The build requires CMake, libclang, and a C/C++ compiler toolchain. At startup, LazyAgent checks and loads the bundled llama.cpp backend before entering the interface. If the model/backend is already usable, it reuses it; it does not clone or rebuild llama.cpp on every launch.

On first launch, LazyAgent checks for the Qwen2.5-0.5B-Instruct Q4_K_M GGUF model. If it is missing or fails SHA-256 verification, LazyAgent downloads it and installs it under the user's application-data directory at `LazyAgent/summarizer/model/`. The model is not stored in the Git repository.

The same `LazyAgent/summarizer/` directory contains:
- `instructions.md` — the summarizer's dedicated instructions.
- `summarizer.md` — compact project and work memory.

After each completed main-agent response, the local model rewrites the memory file. It preserves current tasks, decisions, relevant files, completed work, unfinished work, and blockers. The memory is capped at 6,000 characters; when it approaches the limit, the model compresses and replaces the complete file instead of appending indefinitely. The saved memory is included as supplemental context in the next main-agent request. It does not replace `systemprompt.md`.

If model installation fails, LazyAgent still starts; local memory remains unavailable until the model can be installed.

## Persistent user data

All user data is stored outside the installation directory in one `LazyAgent` folder. Updating or replacing the executable does not remove this folder.

- `config.toml` — active provider plus saved profiles for every provider configured, including each API key, endpoint, and selected model. Re-selecting a previously configured provider restores its saved profile.
- `usage.json` — lifetime and monthly token usage.
- `projects.json` — remembered project folders.
- `lazyagent conversation/conversation pack/` — saved conversations and Markdown transcripts.
- `summarizer/` — local summarizer model, instructions, and long-term work memory.
- `systemprompt.md` — the editable main-agent system prompt.

Location by platform:
- Windows: `%LOCALAPPDATA%\\LazyAgent`
- macOS: `~/Library/Application Support/LazyAgent`
- Linux: `~/.local/share/LazyAgent`

On first launch after this change, LazyAgent copies existing configuration, token usage, project lists, conversations, summarizer files, and the current `systemprompt.md` into the new folder when those destination files do not already exist. The old files are left untouched. API keys are stored in `config.toml`; on Unix, the file is restricted to owner read/write permissions (`0600`). Keep this folder private and do not commit it to a repository.


### OpenCode

Connect an OpenCode Console personal API key or service-account key through `/provider`. Lazy Agent requests the authenticated catalog from `https://opencode.ai/inference/v1/models` and only offers entries declaring Chat Completions support. The request endpoint is `https://opencode.ai/inference/openai/v1/chat/completions`.

OpenCode free-tier chat models are restricted to OpenCode's own clients; external clients can receive HTTP 403 even when those models appear in the catalog. Use a paid model or an eligible OpenCode Go model from another client. A key may need Models: Read permission for discovery.

## Conversation archive

LazyAgent stores conversations independently of project folders and the editable system prompt. The archive is created in the user's local data directory:

`lazyagent conversation/conversation pack/<conversation-name>/conversation.md`

Each conversation has its own folder and Markdown transcript. User messages and LazyAgent responses are stored as separate Markdown sections. The top-left **Chats** button opens the saved conversation list; select a conversation with the arrow keys and press Enter to reopen it. Starting a new conversation or clearing the current one preserves the previous archive.


### xKiro

Choose **xKiro** from `/provider` and enter an API key created in your xKiro account. LazyAgent uses the OpenAI-compatible Chat Completions endpoint at `https://api.xkiro.com/v1` and discovers chat models from the live `GET /v1/models` catalog. The model picker keeps the full vendor-prefixed model IDs (for example, `google/gemini-4-neon`) and marks models with `access_tier: free` as free. Requests use Bearer-token authentication. xKiro's API does not expose GPT or Claude models through its raw API; those are available only in xKCode.
