use egui::Color32;

/// Semantic colors of a studio theme.
///
/// Names follow the Visual Studio environment color categories so that themes can be
/// authored from the official VS color tables.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeTokens {
    /// Window background behind docked panels (VS "Environment background").
    pub ide_bg: Color32,
    /// Title bar, menu bar and toolbar background.
    pub chrome_bg: Color32,
    /// Background of drop-down menus and popups.
    pub popup_bg: Color32,
    /// Border of drop-down menus and popups.
    pub popup_border: Color32,
    /// Hovered menu item background.
    pub menu_hover_bg: Color32,
    /// Hovered menu item text.
    pub menu_hover_text: Color32,
    /// Separator lines.
    pub separator: Color32,
    /// Panel borders.
    pub border: Color32,
    /// Primary text.
    pub text: Color32,
    /// Secondary text and glyphs.
    pub text_weak: Color32,
    /// Disabled text.
    pub text_disabled: Color32,
    /// Tool window body background.
    pub tool_bg: Color32,
    /// Document (editor) background.
    pub document_bg: Color32,
    /// Background of tab strips.
    pub tab_strip_bg: Color32,
    /// Inactive tool window tab text.
    pub tool_tab_text: Color32,
    /// Selected tool window tab background.
    pub tool_tab_selected_bg: Color32,
    /// Selected tool window tab text.
    pub tool_tab_selected_text: Color32,
    /// Hovered tool window tab background.
    pub tool_tab_hover_bg: Color32,
    /// Hovered tool window tab text.
    pub tool_tab_hover_text: Color32,
    /// Selected tab of the focused group (documents and tool windows).
    pub tab_focused_bg: Color32,
    /// Text of [`tab_focused_bg`](Self::tab_focused_bg).
    pub tab_focused_text: Color32,
    /// Selected document tab of an unfocused group.
    pub doc_tab_active_bg: Color32,
    /// Text of [`doc_tab_active_bg`](Self::doc_tab_active_bg).
    pub doc_tab_active_text: Color32,
    /// Unselected document tab background.
    pub doc_tab_inactive_bg: Color32,
    /// Unselected document tab text.
    pub doc_tab_inactive_text: Color32,
    /// Hovered document tab background.
    pub doc_tab_hover_bg: Color32,
    /// Hovered document tab text.
    pub doc_tab_hover_text: Color32,
    /// Line under a tab strip in the color of its selected tab.
    pub tab_underline: Color32,
    /// Auto-hide strip tab background.
    pub autohide_tab_bg: Color32,
    /// Auto-hide strip tab border.
    pub autohide_tab_border: Color32,
    /// Auto-hide strip tab text.
    pub autohide_tab_text: Color32,
    /// Hovered auto-hide tab text and border.
    pub autohide_tab_hover: Color32,
    /// Caption of the active (focused) tool window.
    pub caption_active_bg: Color32,
    /// Caption text of the active tool window.
    pub caption_active_text: Color32,
    /// Caption of inactive tool windows.
    pub caption_inactive_bg: Color32,
    /// Caption text of inactive tool windows.
    pub caption_inactive_text: Color32,
    /// Status bar background.
    pub status_bg: Color32,
    /// Status bar text.
    pub status_text: Color32,
    /// Selection background (lists, text).
    pub selection_bg: Color32,
    /// Selection text.
    pub selection_text: Color32,
    /// Inactive selection background.
    pub selection_inactive_bg: Color32,
    /// Text box background.
    pub input_bg: Color32,
    /// Text box border.
    pub input_border: Color32,
    /// Focused text box border.
    pub input_focus_border: Color32,
    /// Button background.
    pub button_bg: Color32,
    /// Button border.
    pub button_border: Color32,
    /// Hovered button background.
    pub button_hover_bg: Color32,
    /// Hovered button border.
    pub button_hover_border: Color32,
    /// Pressed button background.
    pub button_pressed_bg: Color32,
    /// Pressed button text.
    pub button_pressed_text: Color32,
    /// Accent color (focus, highlights).
    pub accent: Color32,
    /// Hyperlinks.
    pub link: Color32,
    /// Errors.
    pub error: Color32,
    /// Warnings.
    pub warning: Color32,
    /// Success.
    pub success: Color32,
    /// Drop target guide background.
    pub dock_target_bg: Color32,
    /// Drop target guide border.
    pub dock_target_border: Color32,
    /// Drop preview fill.
    pub dock_preview: Color32,
    /// Scroll bar thumb.
    pub scrollbar_thumb: Color32,
}

/// Parses `#RRGGBB` at compile time.
pub const fn hex(code: &str) -> Color32 {
    let bytes = code.as_bytes();
    assert!(bytes.len() == 7 && bytes[0] == b'#', "expected #RRGGBB");
    Color32::from_rgb(
        hex_byte(bytes[1], bytes[2]),
        hex_byte(bytes[3], bytes[4]),
        hex_byte(bytes[5], bytes[6]),
    )
}

const fn hex_digit(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => panic!("invalid hex digit"),
    }
}

const fn hex_byte(high: u8, low: u8) -> u8 {
    hex_digit(high) * 16 + hex_digit(low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex() {
        assert_eq!(hex("#007ACC"), Color32::from_rgb(0, 0x7a, 0xcc));
        assert_eq!(hex("#ffffff"), Color32::WHITE);
    }
}
