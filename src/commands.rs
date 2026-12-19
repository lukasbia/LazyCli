use crate::{App, Message};
use crate::system_prompt;

/// Handle built-in slash commands. Returns true when the input was consumed.
pub(crate) fn handle(app: &mut App, input: &str) -> bool {
    match input {
        "/project" => { app.open_project_picker(); true }
        "/pastsession" => { app.open_session_picker(); true }
        "/newsession" => { app.start_new_session(); true }
        "/stat" => { app.open_stats(); true }
        "/provider" | "/setup" => {
            app.open_provider_picker();
            true
        }
        "/models" => {
            if !app.config.provider.is_empty() && !app.config.api_key.is_empty() {
                app.fetch_provider_models();
            } else {
                app.messages.push(Message {
                    role: "assistant".into(),
                    content: "Connect a provider first with /provider.".into(),
                });
            }
            true
        }
        "/system" => {
            let path = system_prompt::project_prompt_path();
            let prompt = system_prompt::load_project_prompt();
            let detail = if prompt.trim().is_empty() {
                "systemprompt.md is empty. Add your project instructions to this file; changes are loaded on the next message.".to_string()
            } else {
                format!("Project instructions loaded from {} ({} characters).", path.display(), prompt.chars().count())
            };
            app.messages.push(Message { role: "assistant".into(), content: detail });
            true
        }
        "/quit" | "/exit" => {
            app.should_quit = true;
            true
        }
        "/clear" => {
            app.messages.clear();
            app.status = "Conversation cleared".into();
            true
        }
        "/help" => {
            app.messages.push(Message {
                role: "assistant".into(),
                content: "Commands: /project, /pastsession, /newsession, /stat, /provider, /models, /system, /clear, /help, /quit".into(),
            });
            true
        }
        _ => false,
    }
}
