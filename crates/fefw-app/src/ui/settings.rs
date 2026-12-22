//! The Settings page (reference for form pages): sections of labelled rows on the shared
//! label column, built from `super::widgets`.
use gpui_kit::component::button::{Button, ButtonGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, IconName, Selectable, Sizable, h_flex};
use gpui_kit::{Context, IntoElement, ParentElement, Styled, div};

use super::shell::Shell;
use super::widgets::{
    wheel_number,
    VALUE_WIDTH, Width, content, form_row, help_text, page, page_header, scroll_area,
    section,
};
use crate::model::config::Theme;

/// Accent choices: theme data (the colour is the setting itself).
const ACCENTS: [(&str, &str); 4] = [
    ("Blue", "#3b82f6"),
    ("Green", "#22a06b"),
    ("Orange", "#e8803a"),
    ("Pink", "#d4558f"),
];

pub fn view(shell: &Shell, cx: &mut Context<Shell>) -> impl IntoElement {
    let m = shell.model.read(cx);
    let theme = m.config.theme;
    let accent = m.config.accent.clone();
    let dir = m
        .dir
        .as_ref()
        .map_or_else(|| "none".to_string(), |d| d.display().to_string());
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
        .unwrap_or_else(|| "No name build report (ids only)".to_string());

    // One segmented control per choice; the current value is the selected segment.
    let themes = ButtonGroup::new("theme")
        .small()
        .outline()
        .child(
            Button::new("dark")
                .icon(IconName::Moon)
                .label("Dark")
                .selected(theme == Theme::Dark)
                .on_click(cx.listener(|this, _, _, cx| this.set_theme(Theme::Dark, cx))),
        )
        .child(
            Button::new("light")
                .icon(IconName::Sun)
                .label("Light")
                .selected(theme == Theme::Light)
                .on_click(cx.listener(|this, _, _, cx| this.set_theme(Theme::Light, cx))),
        );
    let mut accents = ButtonGroup::new("accent").small().outline().child(
        Button::new("accent-default")
            .label("Default")
            .selected(accent.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.set_accent(None, cx))),
    );
    for (name, hex) in ACCENTS {
        accents = accents.child(
            Button::new(name)
                .label(name)
                .selected(accent.as_deref() == Some(hex))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_accent(Some(hex.to_string()), cx)
                })),
        );
    }

    let body = content(Width::Form)
        .child(
            section(cx, "Appearance")
                .child(form_row("Theme", themes))
                .child(form_row("Accent colour", accents)),
        )
        .child(
            section(cx, "Stats")
                .child(
                    form_row(
                        "Stat budget",
                        Switch::new("stat-budget")
                            .label("Limit each unit's stat points")
                            .checked(budget_on)
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                let per = this.model.read(cx).config.budget().per_level;
                                this.set_budget(*on, per, cx);
                            })),
                    )
                    .help("Limits the 9 stat gains (HP included) to level \u{d7} points per level. Units already over the limit keep their stats and can only be lowered."),
                )
                .child(
                    form_row(
                        "Points per level",
                        {
                            let view = cx.entity().downgrade();
                            wheel_number(&shell.per_level, 1..=50, true, move |window, cx| {
                                let _ = view.update(cx, |v, cx| v.commit_per_level(false, window, cx));
                            })
                            .w(VALUE_WIDTH)
                        },
                    )
                    .help("1 to 50. Press Enter to apply.")
                    .error(per_level_error),
                ),
        )
        .child(
            section(cx, "Files")
                .child(form_row(
                    "Save folder",
                    h_flex()
                        .w_full()
                        .gap_3()
                        .child(div().flex_1().min_w_0().truncate().text_sm().child(dir))
                        .child(
                            Button::new("folder")
                                .small()
                                .icon(IconName::FolderOpen)
                                .label("Change folder\u{2026}")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.change_folder(window, cx)),
                                ),
                        ),
                ))
                .child(
                    form_row(
                        "Names",
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(div().flex_1().min_w_0().text_sm().child(report))
                            .child(
                                Button::new("rebuild")
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .label(if busy { "Building names\u{2026}" } else { "Rebuild names" })
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.rebuild_names(window, cx)
                                    })),
                            ),
                    )
                    .help("Rebuilding reads the game dump and mods again; it takes a few seconds."),
                ),
        )
        .child(help_text(cx, "Settings are stored for this Windows user and apply at once."));

    page(cx)
        .child(page_header(cx, "Settings", None, div()))
        .child(scroll_area("settings").child(body))
}
