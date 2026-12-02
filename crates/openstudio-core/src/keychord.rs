//! Keyboard shortcuts expressed as plain strings such as `"Ctrl+Shift+N"`.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{CommandId, CoreError};

/// A keyboard shortcut written as `Modifier+Modifier+Key`, e.g. `"Ctrl+Shift+N"` or `"F5"`.
///
/// Recognised modifiers are `Ctrl`, `Shift`, `Alt` and `Cmd` (macOS command key; on other
/// platforms it behaves like `Ctrl`). The key name uses egui's key naming (`A`..`Z`, `0`..`9`,
/// `F1`..`F35`, `Enter`, `Escape`, `Delete`, `Plus`, `Minus`, ...).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KeyChord(String);

/// A parsed [`KeyChord`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ParsedChord {
    /// Control (or command on macOS when `cmd` is used).
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt / Option.
    pub alt: bool,
    /// Command key.
    pub cmd: bool,
    /// Key name, normalized to egui naming.
    pub key: String,
}

impl KeyChord {
    /// Creates a chord from a string. Use [`KeyChord::parse`] to validate it.
    pub fn new(chord: impl Into<String>) -> Self {
        Self(chord.into())
    }

    /// The chord as written.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Parses the chord into modifiers and key.
    pub fn parse(&self) -> Result<ParsedChord, CoreError> {
        let mut parsed = ParsedChord::default();
        let parts: Vec<&str> = self
            .0
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        let raw = self.0.trim();
        let parts = if raw.ends_with("++") || raw == "+" {
            let mut parts = parts;
            parts.push("Plus");
            parts
        } else {
            parts
        };
        let Some((key, modifiers)) = parts.split_last() else {
            return Err(CoreError::InvalidKeyChord(self.0.clone()));
        };
        for modifier in modifiers {
            match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => parsed.ctrl = true,
                "shift" => parsed.shift = true,
                "alt" | "option" => parsed.alt = true,
                "cmd" | "command" | "meta" | "super" => parsed.cmd = true,
                _ => return Err(CoreError::InvalidKeyChord(self.0.clone())),
            }
        }
        parsed.key = normalize_key(key);
        if parsed.key.is_empty() {
            return Err(CoreError::InvalidKeyChord(self.0.clone()));
        }
        Ok(parsed)
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for KeyChord {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

fn normalize_key(key: &str) -> String {
    let lower = key.to_ascii_lowercase();
    let named = match lower.as_str() {
        "esc" | "escape" => "Escape",
        "enter" | "return" => "Enter",
        "del" | "delete" => "Delete",
        "ins" | "insert" => "Insert",
        "backspace" => "Backspace",
        "tab" => "Tab",
        "space" => "Space",
        "up" | "arrowup" => "ArrowUp",
        "down" | "arrowdown" => "ArrowDown",
        "left" | "arrowleft" => "ArrowLeft",
        "right" | "arrowright" => "ArrowRight",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "plus" | "=" | "equals" => "Plus",
        "minus" | "-" => "Minus",
        "comma" | "," => "Comma",
        "period" | "." => "Period",
        "slash" | "/" => "Slash",
        "backslash" | "\\" => "Backslash",
        "semicolon" | ";" => "Semicolon",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_owned();
    }
    if key.len() == 1 {
        return key.to_ascii_uppercase();
    }
    if (lower.starts_with('f') && lower[1..].chars().all(|c| c.is_ascii_digit())) && key.len() > 1 {
        return key.to_ascii_uppercase();
    }
    key.to_owned()
}

/// Binds a key chord to a command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyBinding {
    /// The shortcut.
    pub chord: KeyChord,
    /// Command to execute.
    pub command: CommandId,
    /// Arguments passed to the command.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub args: serde_json::Value,
}

impl KeyBinding {
    /// Binds `chord` to `command` without arguments.
    pub fn new(chord: impl Into<KeyChord>, command: impl Into<CommandId>) -> Self {
        Self {
            chord: chord.into(),
            command: command.into(),
            args: serde_json::Value::Null,
        }
    }

    /// Sets the command arguments.
    pub fn with_args(mut self, args: serde_json::Value) -> Self {
        self.args = args;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers_and_keys() {
        let chord = KeyChord::new("Ctrl+Shift+n").parse().unwrap();
        assert!(chord.ctrl && chord.shift && !chord.alt);
        assert_eq!(chord.key, "N");

        assert_eq!(KeyChord::new("F5").parse().unwrap().key, "F5");
        assert_eq!(KeyChord::new("ctrl+esc").parse().unwrap().key, "Escape");
        assert_eq!(KeyChord::new("Ctrl++").parse().unwrap().key, "Plus");
        assert_eq!(KeyChord::new("Ctrl+-").parse().unwrap().key, "Minus");
    }

    #[test]
    fn rejects_garbage() {
        assert!(KeyChord::new("").parse().is_err());
        assert!(KeyChord::new("Hyper+K").parse().is_err());
    }
}
