# Lazy CLI

A Rust terminal AI client with an animated pixel-bunny workspace.

## Build

```sh
cargo build --release
```

Run the executable:

```sh
./target/release/lazy
```

On first launch, enter a provider name, OpenAI-compatible API base URL, model, and API key. The initial implementation uses the `/chat/completions` endpoint.

## Commands

- `/setup` configure a provider
- `/clear` clear the visible conversation
- `/help` show commands
- `/quit` exit

## Configuration

Configuration is stored in the operating system's user config directory under `lazy-cli/config.toml`. On Unix, the file is created with mode `0600`.
