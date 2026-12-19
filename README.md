# Lazy Agent

A small AI client for the terminal, written in Rust.

## Interface

- Minimal terminal layout with a pixel-grid bunny companion
- Bunny rests while idle and animates while a request is running
- Animated thought bubble while the bunny is working
- Activity logs separate from the assistant response pane
- Conversation pane displays assistant responses
- Usage sidebar displays token totals and cached prompt tokens when the provider returns them
- Indeterminate activity bar; no fabricated progress percentage
- PLAN and BUILD modes, switched with `Shift+Tab`
- Provider and model shown in the message composer after configuration

## Providers

Type `/` in the message composer to display the command menu. Select a command by typing it and pressing `Enter`.

Run `/provider` to open the provider picker. Choose a provider with the arrow keys and `Enter`, or click it with the mouse. Enter the API key in the next dialog and press `Enter` to save and activate it. API key input is masked. Press `Esc` to close the dialog.

Configured provider presets:
- OpenAI
- OpenCode
- OpenRouter
- Google Gemini
- DeepSeek
- Mistral
- Groq
- xAI
- Together AI
- Perplexity

After saving a provider key, Lazy Agent loads that provider's available chat models and opens the model picker. Use `/models` at any time to refresh the catalog or switch models. Catalogs use each provider's model-list API where available; Perplexity currently uses its documented Sonar chat-model catalog.

The model picker labels models by likely use:
- `Reasoning` — models whose metadata or model identifier indicates reasoning/thinking support.
- `Coding` — models identified as code-specialized or commonly coding-capable.
- `Text-only` — models whose catalog metadata explicitly reports text input and text output. Models without modality metadata are left untagged.
- `(free)` — models confirmed free by provider metadata or an explicitly free provider tier. OpenRouter and other catalogs use zero-price metadata or explicit free model names; Gemini uses a maintained free-tier model allowlist; Groq's active catalog is marked free under its free developer tier.

Capability labels are discovery hints, not benchmark guarantees. A free label does not bypass rate limits, account eligibility, provider quotas, regional restrictions, or plan requirements. Providers can change model access and pricing.

All listed providers use the shared OpenAI-compatible Chat Completions request path. If a model rejects function/tool parameters, Lazy Agent retries without the optional question tool so ordinary text chat can still work. Models that require a different API protocol are not shown as compatible chat models.

## Commands

- `/provider` — choose a provider and configure its API key
- `/models` — refresh and choose a model for the configured provider
- `/clear` — clear the visible conversation
- `/help` — show available commands
- `/quit` or `Ctrl+C` — exit

## Build

Requires a working Rust toolchain and the platform's native build prerequisites.

```sh
cargo test --all-targets
cargo build --release
```

Run the executable:

```sh
./target/release/lazy-agent
```

## Configuration

Configuration is stored in the operating system's user config directory under `lazy-cli/config.toml`. On Unix, the file is created with mode `0600`.


### OpenCode

Connect an OpenCode Console personal API key or service-account key through `/provider`. Lazy Agent requests the authenticated catalog from `https://opencode.ai/inference/v1/models` and only offers entries declaring Chat Completions support. The request endpoint is `https://opencode.ai/inference/openai/v1/chat/completions`.

OpenCode free-tier chat models are restricted to OpenCode's own clients; external clients can receive HTTP 403 even when those models appear in the catalog. Use a paid model or an eligible OpenCode Go model from another client. A key may need Models: Read permission for discovery.
