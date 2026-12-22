//! Small shared view helpers.
use gpui::{IntoElement, ParentElement, SharedString, Styled, div};
use gpui_component::{ActiveTheme, Theme};

/// The badge shown next to inferred values.
pub fn inferred_badge() -> impl IntoElement {
    div().px_1().text_xs().child("inferred")
}

/// An inline error under a field.
pub fn inline_error(cx: &gpui::App, msg: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_xs()
        .text_color(cx.theme().danger)
        .child(msg.into())
}

/// Parses `#rrggbb` into a colour.
pub fn parse_hex(s: &str) -> Option<gpui::Hsla> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok().map(|v| gpui::rgb(v).into())
}

/// Puts the accent colour (if valid) on the theme's primary colour.
pub fn apply_accent(accent: Option<&str>, cx: &mut gpui::App) {
    if let Some(c) = accent.and_then(parse_hex) {
        Theme::global_mut(cx).colors.primary = c;
    }
}
