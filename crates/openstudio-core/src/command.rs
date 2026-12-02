//! Commands are the unit of behaviour in the studio: menu items, toolbar buttons and key
//! bindings all execute commands by id.

use serde::{Deserialize, Serialize};

use crate::{CommandId, KeyChord};

/// Static description of a command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandDescriptor {
    /// Fully qualified id.
    pub id: CommandId,
    /// Title used for menu items and tooltips.
    pub title: String,
    /// Category shown in command palettes / keyboard settings.
    #[serde(default)]
    pub category: String,
    /// Optional single glyph icon (any Unicode symbol supported by the UI font).
    #[serde(default)]
    pub icon: Option<String>,
    /// Default key binding.
    #[serde(default)]
    pub default_key: Option<KeyChord>,
    /// Longer help text.
    #[serde(default)]
    pub description: String,
}

impl CommandDescriptor {
    /// Creates a command descriptor.
    pub fn new(id: impl Into<CommandId>, title: &str) -> Self {
        Self {
            id: id.into(),
            title: title.to_owned(),
            category: String::new(),
            icon: None,
            default_key: None,
            description: String::new(),
        }
    }

    /// Sets the category.
    pub fn category(mut self, category: &str) -> Self {
        self.category = category.to_owned();
        self
    }

    /// Sets the icon glyph.
    pub fn icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.to_owned());
        self
    }

    /// Sets the default key binding.
    pub fn key(mut self, chord: &str) -> Self {
        self.default_key = Some(KeyChord::new(chord));
        self
    }

    /// Sets the description.
    pub fn describe(mut self, description: &str) -> Self {
        self.description = description.to_owned();
        self
    }
}

/// Dynamic state of a command, queried when its menu item or toolbar button is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandState {
    /// Whether the command can currently run.
    pub enabled: bool,
    /// `Some` for toggle commands, rendered as a check mark.
    pub checked: Option<bool>,
    /// Whether the item is shown at all.
    pub visible: bool,
}

impl CommandState {
    /// Enabled, visible, not a toggle.
    pub const ENABLED: CommandState = CommandState {
        enabled: true,
        checked: None,
        visible: true,
    };

    /// Visible but disabled.
    pub const DISABLED: CommandState = CommandState {
        enabled: false,
        checked: None,
        visible: true,
    };

    /// A toggle command in the given state.
    pub const fn checked(checked: bool) -> CommandState {
        CommandState {
            enabled: true,
            checked: Some(checked),
            visible: true,
        }
    }

    /// Hidden.
    pub const HIDDEN: CommandState = CommandState {
        enabled: false,
        checked: None,
        visible: false,
    };
}

impl Default for CommandState {
    fn default() -> Self {
        Self::ENABLED
    }
}

/// Whether a command or event was consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Handled {
    /// The command was handled; routing stops.
    Yes,
    /// Not handled; routing continues.
    No,
}

impl Handled {
    /// `true` for [`Handled::Yes`].
    pub fn is_handled(self) -> bool {
        matches!(self, Handled::Yes)
    }
}

impl From<bool> for Handled {
    fn from(value: bool) -> Self {
        if value { Handled::Yes } else { Handled::No }
    }
}
