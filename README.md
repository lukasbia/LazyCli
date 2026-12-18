# Lazy CLI

A small, calm AI chat interface for the terminal, written in Rust.

## Interface

- A compact header with Lazy CLI branding and a dedicated bunny room
- An animated activity indicator that stays indeterminate unless a provider exposes real progress
- A pixel-grid bunny rendered with terminal half-block cells
- A fixed desk and laptop inside the bunny room
- A conversation pane with a separate usage sidebar
- Total token usage and cached prompt-token counts when returned by the provider
- A bottom message composer with the active provider and model in muted text
- A focused provider setup screen opened with `/setup`

The bunny is drawn from a reusable pixel sprite and rendered by a Ratatui widget. Its movement and typing animation are driven by the application tick rather than a collection of manually authored image frames.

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
