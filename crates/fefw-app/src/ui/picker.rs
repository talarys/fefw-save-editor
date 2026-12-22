//! A searchable pick-list in a dialog (items, classes, skills), optionally with a quantity.
use std::rc::Rc;

use fefw_data::Category;
use gpui_kit::{
    App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, WindowExt};

use super::shell::AppModel;
use super::widgets::{inferred_badge, inline_error};
use crate::model::search::{Picker, Query, shown};

/// Called with the picked id and the quantity text (empty when the picker has no quantity).
/// `Err` keeps the dialog open and shows the message in it.
pub type OnPick = Rc<dyn Fn(u32, &str, &mut Window, &mut App) -> Result<(), String>>;

const SHOWN_MAX: usize = 150;

pub struct PickerView {
    model: Entity<AppModel>,
    picker: Picker,
    input: Entity<InputState>,
    qty: Option<Entity<InputState>>,
    on_pick: OnPick,
    error: Option<String>,
    _sub: Subscription,
}

impl PickerView {
    /// Opens the dialog. `qty` is the initial quantity text when the picker asks for one.
    pub fn open(
        window: &mut Window,
        cx: &mut App,
        model: Entity<AppModel>,
        title: &str,
        picker: Picker,
        qty: Option<&str>,
        on_pick: OnPick,
    ) {
        let view = cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
            let qty = qty.map(|q| {
                let q = q.to_string();
                cx.new(|cx| InputState::new(window, cx).default_value(q))
            });
            let sub = cx.subscribe_in(&input, window, |_, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            });
            PickerView {
                model,
                picker,
                input,
                qty,
                on_pick,
                error: None,
                _sub: sub,
            }
        });
        let title = title.to_string();
        let focus = view.read(cx).input.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title(title.clone()).child(view.clone())
        });
        focus.update(cx, |i, cx| i.focus(window, cx));
    }
}

impl Render for PickerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let q = Query::parse(&self.input.read(cx).value());
        let options = self
            .model
            .read(cx)
            .state
            .as_ref()
            .map(|st| self.picker.options(&st.names, &q))
            .unwrap_or_default();
        let total = options.len();
        let mut list = div()
            .id("picker-list")
            .flex()
            .flex_col()
            .gap_1()
            .h(px(320.0))
            .overflow_y_scroll();
        for (id, label) in options.into_iter().take(SHOWN_MAX) {
            let inferred = label.inferred;
            let text = shown(&label);
            let hex = format!("{id:08x}");
            let b = Button::new(("pick", id as usize))
                .label(text)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let qty = this
                        .qty
                        .as_ref()
                        .map(|q| q.read(cx).value().to_string())
                        .unwrap_or_default();
                    let f = this.on_pick.clone();
                    match f(id, &qty, window, cx) {
                        Ok(()) => window.close_dialog(cx),
                        Err(e) => {
                            this.error = Some(e);
                            cx.notify();
                        }
                    }
                }));
            let mut row = div().flex().items_center().gap_2().child(b);
            if inferred {
                row = row.child(inferred_badge());
            }
            list = list.child(row.child(div().text_xs().text_color(muted).child(hex)));
        }
        let mut col = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.input));
        if self.picker.cat == Category::Item && self.picker.kind.is_some() {
            let any = self.picker.any_type;
            col = col.child(
                Checkbox::new("any-type")
                    .label("any type")
                    .checked(any)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.picker.any_type = *v;
                        cx.notify();
                    })),
            );
        }
        if let Some(q) = &self.qty {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child("Quantity")
                    .child(div().w(px(120.0)).child(Input::new(q))),
            );
        }
        if let Some(e) = &self.error {
            col = col.child(inline_error(cx, e.clone()));
        }
        col = col.child(list);
        if total > SHOWN_MAX {
            col = col.child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(format!("{total} matches; showing {SHOWN_MAX}. Type to narrow.")),
            );
        } else if total == 0 {
            col = col.child(div().text_xs().text_color(muted).child("No matches"));
        }
        col
    }
}
