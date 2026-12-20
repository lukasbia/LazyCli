use serde::{Deserialize, Serialize};
use std::{fs, io};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct MessageBlock {
    pub message: String,
    pub next: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Automation {
    pub blocks: Vec<MessageBlock>,
    pub loops: u32,
}

impl Default for Automation {
    fn default() -> Self {
        Self {
            blocks: vec![MessageBlock {
                message: String::new(),
                next: None,
            }],
            loops: 1,
        }
    }
}

fn path() -> std::path::PathBuf {
    crate::storage::root().join("automations.json")
}

pub(crate) fn load() -> Automation {
    fs::read_to_string(path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub(crate) fn save(data: &Automation) -> io::Result<()> {
    let path = path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(data).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_automation_has_one_message_block_and_one_loop() {
        let automation = Automation::default();
        assert_eq!(automation.blocks.len(), 1);
        assert_eq!(automation.loops, 1);
    }
}
