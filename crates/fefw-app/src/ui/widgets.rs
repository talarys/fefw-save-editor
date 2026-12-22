//! Small shared view helpers.
use gpui_kit::{IntoElement, ParentElement, SharedString, Styled, div};
use gpui_kit::component::{ActiveTheme, Theme};

/// The badge shown next to inferred values.
pub fn inferred_badge() -> impl IntoElement {
    div().px_1().text_xs().child("inferred")
}

/// An inline error under a field.
pub fn inline_error(cx: &gpui_kit::App, msg: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_xs()
        .text_color(cx.theme().danger)
        .child(msg.into())
}

/// Parses `#rrggbb` into a colour.
pub fn parse_hex(s: &str) -> Option<gpui_kit::Hsla> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok().map(|v| gpui_kit::rgb(v).into())
}

/// Puts the accent colour (if valid) on the theme's primary colour.
pub fn apply_accent(accent: Option<&str>, cx: &mut gpui_kit::App) {
    if let Some(c) = accent.and_then(parse_hex) {
        Theme::global_mut(cx).colors.primary = c;
    }
}
