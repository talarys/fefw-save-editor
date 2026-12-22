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

use gpui_kit::{App, AppContext, Bounds, WindowBounds, WindowOptions, size};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::component::Theme;

use crate::model::config::{self, Args, Config};

pub fn run(args: Args) {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
        gpui_kit::init(cx);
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
        gpui_kit::open_window(window_options(cx), cx, move |window, cx| {
            window.set_window_title("Fortune's Weave Save Editor");
            cx.new(|cx| shell::Shell::new(args, cfg, window, cx))
        })
        .detach();
        cx.activate(true);
    });
}

/// A 1200x800 window (centered) that can shrink to 960x640, the smallest size the
/// sidebar plus the Units list and detail still fit in. Window sizes are physical
/// window geometry, hence pixels. The app draws its own title bar (gpui-kit TitleBar).
fn window_options(cx: &mut App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(gpui_kit::px(1200.0), gpui_kit::px(800.0)),
            cx,
        ))),
        window_min_size: Some(size(gpui_kit::px(960.0), gpui_kit::px(640.0))),
        ..gpui_kit::component::TitleBar::window_options()
    }
}
