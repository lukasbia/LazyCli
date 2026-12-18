# Lazy CLI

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
- OpenCode (live model discovery)
- OpenRouter
- Google Gemini
- DeepSeek
- Mistral
- Groq
- xAI
- Together AI
- Perplexity

The current request implementation uses an OpenAI-compatible chat-completions endpoint. Provider model availability and API capabilities are controlled by each provider and can change.

## Commands

- `/provider` — choose a provider and configure its API key
- `/models` — refresh and choose an OpenCode model (only when OpenCode is configured)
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
./target/release/lazy
```

## Configuration

Configuration is stored in the operating system's user config directory under `lazy-cli/config.toml`. On Unix, the file is created with mode `0600`.


### OpenCode

Connect an OpenCode Console personal API key or service-account key through `/provider`. After saving the key, Lazy CLI requests the authenticated catalog from `https://opencode.ai/inference/v1/models` and opens a model picker. Use the arrow keys and Enter, or click a model. Run `/models` later to refresh or change it.

Lazy CLI currently offers only catalog entries that declare the OpenAI Chat Completions API, because its chat and question-tool implementation uses that protocol. The request endpoint is `https://opencode.ai/inference/openai/v1/chat/completions`. Models using Responses, Anthropic Messages, Gemini, or other API families are not shown yet.

OpenCode documents that free-tier chat models are only available from within OpenCode; external clients receive HTTP 403 even with an API key. Use a paid model or an eligible OpenCode Go model from another client. A key may also need the Models: Read permission for model discovery. Model access and billing are controlled by OpenCode.
