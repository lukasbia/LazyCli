use base64::{engine::general_purpose::STANDARD, Engine as _};
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use std::io::Cursor;
use xcap::{
    image::{DynamicImage, ImageFormat},
    Monitor,
};

pub(crate) struct ComputerResult {
    pub(crate) text: String,
    pub(crate) screenshot_base64: Option<String>,
}

pub(crate) fn execute(arguments: &serde_json::Value) -> Result<ComputerResult, String> {
    let action = arguments["action"].as_str().unwrap_or_default();
    match action {
        "screenshot" => screenshot(),
        "click" | "move" | "scroll" | "type" | "key" => {
            let mut enigo = Enigo::new(&Settings::default())
                .map_err(|error| format!("Could not connect to desktop input: {error}"))?;
            match action {
                "click" => {
                    let x = coordinate(arguments, "x")?;
                    let y = coordinate(arguments, "y")?;
                    let button = match arguments["button"].as_str().unwrap_or("left") {
                        "left" => Button::Left,
                        "right" => Button::Right,
                        "middle" => Button::Middle,
                        other => return Err(format!("Unsupported mouse button: {other}")),
                    };
                    enigo
                        .move_mouse(x, y, Coordinate::Abs)
                        .map_err(|e| e.to_string())?;
                    enigo
                        .button(button, Direction::Click)
                        .map_err(|e| e.to_string())?;
                    Ok(ComputerResult {
                        text: format!(
                            "Clicked {} mouse button at ({x}, {y}).",
                            arguments["button"].as_str().unwrap_or("left")
                        ),
                        screenshot_base64: None,
                    })
                }
                "move" => {
                    let x = coordinate(arguments, "x")?;
                    let y = coordinate(arguments, "y")?;
                    enigo
                        .move_mouse(x, y, Coordinate::Abs)
                        .map_err(|e| e.to_string())?;
                    Ok(ComputerResult {
                        text: format!("Moved pointer to ({x}, {y})."),
                        screenshot_base64: None,
                    })
                }
                "scroll" => {
                    let amount = arguments["amount"].as_i64().unwrap_or(0).clamp(-100, 100) as i32;
                    let axis = match arguments["axis"].as_str().unwrap_or("vertical") {
                        "vertical" => Axis::Vertical,
                        "horizontal" => Axis::Horizontal,
                        other => return Err(format!("Unsupported scroll axis: {other}")),
                    };
                    enigo.scroll(amount, axis).map_err(|e| e.to_string())?;
                    Ok(ComputerResult {
                        text: format!(
                            "Scrolled {} by {amount}.",
                            arguments["axis"].as_str().unwrap_or("vertical")
                        ),
                        screenshot_base64: None,
                    })
                }
                "type" => {
                    let text = arguments["text"]
                        .as_str()
                        .ok_or("The text field is required")?;
                    if text.len() > 8192 {
                        return Err("Typed text exceeds the 8 KiB limit".into());
                    }
                    enigo.text(text).map_err(|e| e.to_string())?;
                    Ok(ComputerResult {
                        text: format!("Typed {} characters.", text.chars().count()),
                        screenshot_base64: None,
                    })
                }
                "key" => {
                    let name = arguments["key"]
                        .as_str()
                        .ok_or("The key field is required")?;
                    press_shortcut(&mut enigo, name)?;
                    Ok(ComputerResult {
                        text: format!("Pressed {name}."),
                        screenshot_base64: None,
                    })
                }
                _ => unreachable!(),
            }
        }
        _ => Err("action must be screenshot, click, move, scroll, type, or key".into()),
    }
}

fn coordinate(arguments: &serde_json::Value, name: &str) -> Result<i32, String> {
    let value = arguments[name]
        .as_i64()
        .ok_or_else(|| format!("{name} must be an integer"))?;
    if !(0..=32767).contains(&value) {
        return Err(format!("{name} must be between 0 and 32767"));
    }
    Ok(value as i32)
}

fn press_shortcut(enigo: &mut Enigo, shortcut: &str) -> Result<(), String> {
    let keys = shortcut
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| parse_key(part).ok_or_else(|| format!("Unsupported key: {part}")))
        .collect::<Result<Vec<_>, _>>()?;
    let (main_key, modifiers) = keys.split_last().ok_or("The key field is empty")?;
    if modifiers
        .iter()
        .any(|key| !matches!(key, Key::Control | Key::Shift | Key::Alt | Key::Meta))
    {
        return Err("Only Ctrl, Shift, Alt, and Meta can be used as shortcut modifiers".into());
    }
    for modifier in modifiers {
        enigo
            .key(*modifier, Direction::Press)
            .map_err(|error| error.to_string())?;
    }
    let result = enigo
        .key(*main_key, Direction::Click)
        .map_err(|error| error.to_string());
    for modifier in modifiers.iter().rev() {
        enigo
            .key(*modifier, Direction::Release)
            .map_err(|error| error.to_string())?;
    }
    result
}

fn parse_key(name: &str) -> Option<Key> {
    Some(match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => Key::Return,
        "escape" | "esc" => Key::Escape,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "space" => Key::Space,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "ctrl" | "control" => Key::Control,
        "shift" => Key::Shift,
        "alt" => Key::Alt,
        "meta" | "super" | "win" | "command" => Key::Meta,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        value if value.chars().count() == 1 => Key::Unicode(value.chars().next()?),
        _ => return None,
    })
}

fn screenshot() -> Result<ComputerResult, String> {
    let monitors = Monitor::all().map_err(|error| format!("Could not list displays: {error}"))?;
    let monitor = monitors
        .iter()
        .find(|monitor| monitor.is_primary().unwrap_or(false))
        .or_else(|| monitors.first())
        .ok_or("No display is available for screenshot capture")?;
    let image = monitor
        .capture_image()
        .map_err(|error| format!("Screenshot failed: {error}"))?;
    let width = image.width();
    let height = image.height();
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .map_err(|error| format!("Could not encode screenshot: {error}"))?;
    Ok(ComputerResult {
        text: format!("Captured primary display ({width}x{height})."),
        screenshot_base64: Some(STANDARD.encode(cursor.into_inner())),
    })
}
