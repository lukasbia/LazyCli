# Lazy CLI

A Rust terminal AI client with a minimal chat interface and a small bunny workspace.

## Interface

- Header with Lazy CLI branding and bunny room
- Indeterminate activity bar while the assistant is working
- Conversation view with a separate usage panel
- Token and cached-token counters when reported by the provider
- Bottom message composer with the active provider and model shown in muted text
- Provider setup opened with `/setup`

The bunny and desk are currently rendered as a terminal-character prototype. A later interface pass can replace this with a true pixel-cell sprite and more detailed idle/typing frames.

## Build

```sh
cargo build --release
```

Run the executable:

```sh
./target/release/lazy
```

## Keyboard and commands

- Type a message and press `Enter` to send
- `/setup` configure an OpenAI-compatible provider
- `/clear` clear the visible conversation
- `/help` show commands
- `/quit` or `Ctrl+C` exit

## Configuration

Configuration is stored in the operating system's user config directory under `lazy-cli/config.toml`. On Unix, the file is created with mode `0600`.
