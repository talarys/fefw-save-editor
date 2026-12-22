//! gpui views. Task 1: one empty window, to prove the toolchain and pins.
use crate::model::config::Args;
use gpui::{App, AppContext, Context, IntoElement, ParentElement, Render, Styled, Window, div};
use gpui_component::Root;

struct Empty;

impl Render for Empty {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child("")
    }
}

pub fn run(_args: Args) {
    gpui_platform::application().run(|cx: &mut App| {
        gpui_component::init(cx);
        cx.open_window(gpui::WindowOptions::default(), |window, cx| {
            window.set_window_title("Fortune's Weave Save Editor");
            let view = cx.new(|_| Empty);
            cx.new(|cx| Root::new(view, window, cx))
        })
        .detach();
    });
}
