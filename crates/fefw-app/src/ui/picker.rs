//! A searchable pick-list in a dialog (items, classes, skills), optionally with a quantity.
use std::rc::Rc;

use fefw_data::Category;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Icon, IconName, StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, div, rems,
};

use super::shell::AppModel;
use super::widgets::{VALUE_WIDTH, wheel_number, help_text, inferred_badge, inline_error, selectable_row};
use crate::model::convoy::STACK_MAX;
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
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search by name or hex id"));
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
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .w(rems(34.0).to_pixels(window.rem_size()))
                .title(div().font_semibold().child(title.clone()))
                .child(view.clone())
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
        let mut list = v_flex()
            .gap_0p5()
            .h(rems(20.0))
            .overflow_y_scrollbar()
            .id("picker-list");
        for (id, label) in options.into_iter().take(SHOWN_MAX) {
            let inferred = label.inferred;
            let text = shown(&label);
            let hex = format!("{id:08x}");
            let row = selectable_row(cx, ("pick", id as usize), false)
                .child(div().flex_1().min_w_0().truncate().child(text))
                .children(inferred.then(inferred_badge))
                .child(
                    div()
                        .flex_none()
                        .w(rems(5.5))
                        .text_xs()
                        .font_family("monospace")
                        .text_color(muted)
                        .child(hex),
                )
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
            list = list.child(row);
        }
        let mut col = v_flex().gap_3().child(
            Input::new(&self.input)
                .prefix(Icon::new(IconName::Search).size_4().text_color(muted))
                .cleanable(true),
        );
        if self.picker.cat == Category::Item && self.picker.kind.is_some() {
            let any = self.picker.any_type;
            col = col.child(
                Checkbox::new("any-type")
                    .label("Any type")
                    .checked(any)
                    .on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.picker.any_type = *v;
                        cx.notify();
                    })),
            );
        }
        if let Some(q) = &self.qty {
            col = col.child(
                h_flex()
                    .gap_3()
                    .text_sm()
                    .child("Quantity")
                    .child(wheel_number(q, 1..=i64::from(STACK_MAX), true, |_, _| {}).w(VALUE_WIDTH)),
            );
        }
        if let Some(e) = &self.error {
            col = col.child(inline_error(cx, e.clone()));
        }
        col = col.child(list);
        if total > SHOWN_MAX {
            col = col.child(help_text(
                cx,
                format!("{total} matches; showing {SHOWN_MAX}. Type to narrow."),
            ));
        } else if total == 0 {
            col = col.child(help_text(cx, "No matches."));
        }
        col
    }
}
