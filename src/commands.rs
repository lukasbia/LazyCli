use crate::{App, Message};

/// Handle built-in slash commands. Returns true when the input was consumed.
pub(crate) fn handle(app: &mut App, input: &str) -> bool {
    match input {
        "/project" => {
            app.open_project_picker();
            true
        }
        "/automation" | "/automations" => {
            app.open_automation();
            true
        }
        "/thinking" => {
            if !crate::chat::supports_thinking(&app.config) {
                app.status = format!(
                    "Thinking levels are not supported by {} / {}.",
                    app.config.provider, app.config.model
                );
            } else {
                app.status = format!("Current thinking level: {}. Use /thinking low, /thinking medium, or /thinking high.", app.config.thinking_level);
            }
            true
        }
        "/pastsession" | "/history" => {
            app.open_session_picker();
            true
        }
        "/newsession" | "/new" => {
            app.start_new_session();
            true
        }
        "/stat" | "/usage" => {
            app.open_stats();
            true
        }
        "/provider" | "/setup" | "/connect" => {
            app.open_provider_picker();
            true
        }
        "/model" | "/models" => {
            if !app.config.provider.is_empty() && !app.config.api_key.is_empty() {
                app.fetch_provider_models();
            } else {
                app.messages.push(Message::new(
                    "assistant",
                    "Connect a provider first with /provider.".into(),
                ));
            }
            true
        }
        "/systempromt" | "/instructions" => {
            app.open_system_prompt_editor();
            true
        }
        "/system" => {
            let path = crate::system_prompt::prompt_path();
            let detail = match crate::system_prompt::load_prompt() {
                Ok(prompt) => format!(
                    "Main system prompt loaded from {} ({} characters).",
                    path.display(),
                    prompt.chars().count()
                ),
                Err(error) => error,
            };
            app.messages.push(Message::new("assistant", detail));
            true
        }
        "/quit" | "/exit" => {
            app.should_quit = true;
            true
        }
        "/clear" => {
            app.persist_current_session();
            app.messages.clear();
            app.active_session_path = None;
            app.status = "Conversation cleared · previous conversation archived".into();
            true
        }
        "/help" => {
            app.messages.push(Message::new("assistant", "Conversation: /new, /history, /clear · Workspace: /project, /automations · AI: /connect, /model, /thinking, /instructions · Settings: /usage, /help, /quit".into()));
            true
        }
        _ if input.starts_with("/thinking ") => {
            let level = input.trim_start_matches("/thinking").trim();
            app.set_thinking_level(level);
            true
        }
        _ => false,
    }
}
