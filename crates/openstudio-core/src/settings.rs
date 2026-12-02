//! Declarative plugin settings. The studio renders an Options page for every plugin from
//! these descriptors and stores the values per workspace profile.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The kind of value a setting holds, which also decides the editor shown for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SettingKind {
    /// Checkbox.
    Bool,
    /// Integer with optional bounds.
    Int {
        /// Lower bound.
        #[serde(default)]
        min: Option<i64>,
        /// Upper bound.
        #[serde(default)]
        max: Option<i64>,
    },
    /// Floating point number with optional bounds.
    Float {
        /// Lower bound.
        #[serde(default)]
        min: Option<f64>,
        /// Upper bound.
        #[serde(default)]
        max: Option<f64>,
    },
    /// Single line text.
    Text,
    /// Multi-line text.
    MultilineText,
    /// Password-style text (masked in the UI).
    Secret,
    /// One value out of a fixed list.
    Enum {
        /// Allowed values.
        options: Vec<String>,
    },
}

/// Describes one setting of a plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingDescriptor {
    /// Key inside the plugin's settings object.
    pub key: String,
    /// Human readable label.
    pub label: String,
    /// Longer help text.
    #[serde(default)]
    pub description: String,
    /// Value kind.
    pub kind: SettingKind,
    /// Default value.
    pub default: Value,
}

impl SettingDescriptor {
    /// A boolean setting.
    pub fn bool(key: &str, label: &str, default: bool) -> Self {
        Self::new(key, label, SettingKind::Bool, Value::Bool(default))
    }

    /// An integer setting.
    pub fn int(key: &str, label: &str, default: i64, min: Option<i64>, max: Option<i64>) -> Self {
        Self::new(
            key,
            label,
            SettingKind::Int { min, max },
            Value::from(default),
        )
    }

    /// A float setting.
    pub fn float(key: &str, label: &str, default: f64, min: Option<f64>, max: Option<f64>) -> Self {
        Self::new(
            key,
            label,
            SettingKind::Float { min, max },
            Value::from(default),
        )
    }

    /// A single line text setting.
    pub fn text(key: &str, label: &str, default: &str) -> Self {
        Self::new(key, label, SettingKind::Text, Value::from(default))
    }

    /// A multi-line text setting.
    pub fn multiline(key: &str, label: &str, default: &str) -> Self {
        Self::new(key, label, SettingKind::MultilineText, Value::from(default))
    }

    /// A secret text setting.
    pub fn secret(key: &str, label: &str) -> Self {
        Self::new(key, label, SettingKind::Secret, Value::from(""))
    }

    /// A choice between fixed options.
    pub fn choice(key: &str, label: &str, options: &[&str], default: &str) -> Self {
        Self::new(
            key,
            label,
            SettingKind::Enum {
                options: options.iter().map(|o| (*o).to_owned()).collect(),
            },
            Value::from(default),
        )
    }

    /// Generic constructor.
    pub fn new(key: &str, label: &str, kind: SettingKind, default: Value) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            description: String::new(),
            kind,
            default,
        }
    }

    /// Adds a description.
    pub fn describe(mut self, description: &str) -> Self {
        self.description = description.to_owned();
        self
    }

    /// Clamps or replaces `value` so that it is valid for this setting.
    pub fn coerce(&self, value: &Value) -> Value {
        match &self.kind {
            SettingKind::Bool => value
                .as_bool()
                .map(Value::Bool)
                .unwrap_or_else(|| self.default.clone()),
            SettingKind::Int { min, max } => match value.as_i64() {
                Some(mut v) => {
                    if let Some(min) = min {
                        v = v.max(*min);
                    }
                    if let Some(max) = max {
                        v = v.min(*max);
                    }
                    Value::from(v)
                }
                None => self.default.clone(),
            },
            SettingKind::Float { min, max } => match value.as_f64().filter(|v| v.is_finite()) {
                Some(mut v) => {
                    if let Some(min) = min {
                        v = v.max(*min);
                    }
                    if let Some(max) = max {
                        v = v.min(*max);
                    }
                    Value::from(v)
                }
                None => self.default.clone(),
            },
            SettingKind::Text | SettingKind::MultilineText | SettingKind::Secret => {
                if value.is_string() {
                    value.clone()
                } else {
                    self.default.clone()
                }
            }
            SettingKind::Enum { options } => match value.as_str() {
                Some(v) if options.iter().any(|o| o == v) => value.clone(),
                _ => self.default.clone(),
            },
        }
    }
}

/// Builds the default settings object for a list of descriptors.
pub fn default_settings(descriptors: &[SettingDescriptor]) -> Value {
    let mut map = Map::new();
    for descriptor in descriptors {
        map.insert(descriptor.key.clone(), descriptor.default.clone());
    }
    Value::Object(map)
}

/// Overlays `overrides` on the defaults of `descriptors`, coercing invalid values.
///
/// Keys in `overrides` that have no descriptor are preserved so that settings written by a
/// newer plugin version survive a downgrade.
pub fn effective_settings(descriptors: &[SettingDescriptor], overrides: &Value) -> Value {
    let mut map = match overrides {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    for descriptor in descriptors {
        let value = match map.get(&descriptor.key) {
            Some(value) => descriptor.coerce(value),
            None => descriptor.default.clone(),
        };
        map.insert(descriptor.key.clone(), value);
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn effective_settings_merge_and_coerce() {
        let descriptors = vec![
            SettingDescriptor::bool("stream", "Stream", true),
            SettingDescriptor::int("rows", "Rows", 1000, Some(1), Some(5000)),
            SettingDescriptor::choice("model", "Model", &["small", "large"], "small"),
        ];
        let merged = effective_settings(
            &descriptors,
            &json!({ "rows": 99999, "model": "huge", "extra": 1 }),
        );
        assert_eq!(
            merged,
            json!({ "stream": true, "rows": 5000, "model": "small", "extra": 1 })
        );
        assert_eq!(
            default_settings(&descriptors),
            json!({ "stream": true, "rows": 1000, "model": "small" })
        );
    }
}
