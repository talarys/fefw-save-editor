//! The Settings page.
use gpui_kit::{Context, IntoElement, ParentElement, Styled, div, px};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable};

use super::shell::Shell;
use super::widgets::inline_error;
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
    let budget_on = m.config.stat_budget;
    let per_level_error = shell.per_level_error.clone();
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
        .child({
            let mut col = div()
                .flex()
                .flex_col()
                .gap_2()
                .child("Stat budget")
                .child(
                    Switch::new("stat-budget")
                        .label("Limit each unit's stat points")
                        .checked(budget_on)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            let per = this.model.read(cx).config.budget().per_level;
                            this.set_budget(*on, per, cx);
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child("Points per level")
                        .child(div().w(px(80.0)).child(Input::new(&shell.per_level))),
                );
            if let Some(e) = per_level_error {
                col = col.child(inline_error(cx, e));
            }
            col.child(div().text_sm().text_color(muted).child(
                "Limits each unit's 9 stat gains (HP included) to level \u{d7} points per level. Units already over the limit are left as they are and can only be lowered.",
            ))
        })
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
