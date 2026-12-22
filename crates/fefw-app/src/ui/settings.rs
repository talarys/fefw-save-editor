//! The Settings page.
use gpui::{Context, IntoElement, ParentElement, Styled, div};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::{ActiveTheme, Disableable};

use super::shell::Shell;
use crate::model::config::Theme;

const ACCENTS: [(&str, &str); 4] = [
    ("Blue", "#3b82f6"),
    ("Green", "#22a06b"),
    ("Orange", "#e8803a"),
    ("Pink", "#d4558f"),
];

pub fn view(shell: &Shell, cx: &mut Context<Shell>) -> impl IntoElement {
    let m = shell.model.read(cx);
    let muted = cx.theme().muted_foreground;
    let theme = m.config.theme;
    let accent = m.config.accent.clone();
    let dir = m
        .dir
        .as_ref()
        .map_or_else(String::new, |d| d.display().to_string());
    let busy = m.busy_names;
    let report = m
        .state
        .as_ref()
        .and_then(|s| s.names.report())
        .map(|r| {
            format!(
                "{} warning(s), {} collision(s), {} mod file(s)",
                r.warnings.len(),
                r.collisions.len(),
                r.mod_files
            )
        })
        .unwrap_or_else(|| "no name build report (ids only)".to_string());

    let mut accents = div().flex().gap_2().child(
        Button::new("accent-default")
            .label("Default")
            .on_click(cx.listener(|this, _, _, cx| this.set_accent(None, cx))),
    );
    for (name, hex) in ACCENTS {
        let b = Button::new(name)
            .label(name)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_accent(Some(hex.to_string()), cx)
            }));
        accents = accents.child(if accent.as_deref() == Some(hex) {
            b.primary()
        } else {
            b
        });
    }
    let th = |id: &'static str, t: Theme, label: &'static str| {
        let b = Button::new(id)
            .label(label)
            .on_click(cx.listener(move |this, _, _, cx| this.set_theme(t, cx)));
        if theme == t { b.primary() } else { b }
    };
    let dark = th("dark", Theme::Dark, "Dark");
    let light = th("light", Theme::Light, "Light");

    div()
        .p_4()
        .flex()
        .flex_col()
        .gap_4()
        .child(div().text_lg().child("Settings"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child("Theme")
                .child(div().flex().gap_2().child(dark).child(light)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child("Accent colour")
                .child(accents),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child("Save folder")
                .child(div().text_sm().text_color(muted).child(dir))
                .child(
                    Button::new("folder")
                        .label("Change\u{2026}")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.change_folder(window, cx)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child("Names")
                .child(div().text_sm().text_color(muted).child(report))
                .child(
                    Button::new("rebuild")
                        .label(if busy {
                            "Building\u{2026}"
                        } else {
                            "Rebuild names"
                        })
                        .disabled(busy)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.rebuild_names(window, cx)),
                        ),
                ),
        )
}
