//! gpui views: thin; the logic lives in `crate::model`.
pub mod actions;
pub mod convoy;
pub mod flags;
pub mod picker;
pub mod player;
pub mod settings;
pub mod shell;
pub mod supports;
pub mod units;
pub mod widgets;

use gpui::{AppContext, WindowOptions};
use gpui_component::theme::ThemeMode;
use gpui_component::{Root, Theme};

use crate::model::config::{self, Args, Config};

pub fn run(args: Args) {
    gpui_platform::application().run(move |cx| {
        gpui_component::init(cx);
        let cfg = config::app_dir()
            .map(|d| Config::load(&d))
            .unwrap_or_default();
        let mode = match cfg.theme {
            config::Theme::Dark => ThemeMode::Dark,
            config::Theme::Light => ThemeMode::Light,
        };
        Theme::change(mode, None, cx);
        widgets::apply_accent(cfg.accent.as_deref(), cx);
        actions::bind(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.open_window(WindowOptions::default(), move |window, cx| {
            window.set_window_title("Fortune's Weave Save Editor");
            let shell = cx.new(|cx| shell::Shell::new(args, cfg, window, cx));
            cx.new(|cx| Root::new(shell, window, cx))
        })
        .detach();
        cx.activate(true);
    });
}
