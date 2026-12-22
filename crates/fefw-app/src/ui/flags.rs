//! The Flags page: a searchable, scrolling table of every flag with an inline value editor.
use std::rc::Rc;

use gpui_kit::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px, uniform_list,
};
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};

use super::shell::{AppModel, Page};
use super::widgets::{inferred_badge, inline_error, wheel_number};
use crate::model::flags::{FlagRow, filter, flag_rows, set_flag};
use crate::model::search::Query;

pub struct FlagsView {
    model: Entity<AppModel>,
    search: Entity<InputState>,
    value: Entity<InputState>,
    synced: String,
    error: Option<String>,
    rows: Rc<Vec<FlagRow>>,
    /// Indices into `rows` that pass the search and the changed-only toggle.
    shown: Rc<Vec<usize>>,
    changed_only: bool,
    selected: Option<(usize, u32)>,
    slot: Option<usize>,
    away: bool,
    scroll: gpui_kit::UniformListScrollHandle,
    _subs: Vec<Subscription>,
}

impl FlagsView {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search flags"));
        let value = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe_in(&search, window, |this, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    this.refilter(cx);
                }
            }),
            cx.subscribe_in(&value, window, |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.commit(false, window, cx);
                }
            }),
            cx.observe_in(&model, window, |this, _, window, cx| this.sync(window, cx)),
        ];
        FlagsView {
            model,
            search,
            value,
            synced: String::new(),
            error: None,
            rows: Rc::new(Vec::new()),
            shown: Rc::new(Vec::new()),
            changed_only: false,
            selected: None,
            slot: None,
            away: true,
            scroll: gpui_kit::UniformListScrollHandle::new(),
            _subs: subs,
        }
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.focus(window, cx));
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let q = Query::parse(&self.search.read(cx).value());
        self.shown = Rc::new(filter(&self.rows, &q, self.changed_only));
        cx.notify();
    }

    /// Rebuilds the rows (once per model change, never per keystroke) and keeps the value
    /// field in step with the selected flag.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.read(cx).page != Page::Flags {
            self.away = true;
            return;
        }
        let rows = self.model.read(cx).state.as_ref().map(|st| {
            (st.slot, flag_rows(&st.session, st.slot, &st.names))
        });
        let Some((slot, rows)) = rows else { return };
        let mut force = std::mem::take(&mut self.away);
        if self.slot != Some(slot) {
            self.slot = Some(slot);
            self.selected = None;
            force = true;
        }
        self.rows = Rc::new(rows);
        self.refilter(cx);
        let want = self
            .selected
            .and_then(|(m, h)| self.rows.iter().find(|r| r.map == m && r.hash == h))
            .map(|r| r.value.to_string());
        if want.is_none() && self.selected.is_some() {
            self.selected = None;
            force = true;
        }
        let want = want.unwrap_or_default();
        if force || want != self.synced {
            self.value
                .update(cx, |i, cx| i.set_value(want.clone(), window, cx));
            self.synced = want;
            self.error = None;
        }
        cx.notify();
    }

    fn select(&mut self, map: usize, hash: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some((map, hash));
        self.synced = "\u{0}".into();
        self.sync(window, cx);
    }

    fn commit(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((map, hash)), Some(slot)) = (self.selected, self.slot) else {
            return;
        };
        let text = self.value.read(cx).value().to_string();
        if !force && text == self.synced {
            return;
        }
        let r = self.model.update(cx, |m, cx| {
            let r = match m.state.as_mut() {
                Some(st) => set_flag(st, slot, map, hash, &text),
                None => Err("No save is open".to_string()),
            };
            cx.notify();
            r
        });
        self.error = r.err();
        if self.error.is_none() {
            self.synced = "\u{0}".into();
        }
        self.sync(window, cx);
    }
}

impl Render for FlagsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        if self.model.read(cx).state.is_none() {
            return div().p_4().child("No save is open").into_any_element();
        }
        let selected = self.selected;
        let rows = self.rows.clone();
        let shown = self.shown.clone();
        let this = cx.entity();
        let list = uniform_list("flag-rows", shown.len(), {
            let (rows, shown) = (rows.clone(), shown.clone());
            move |range, _, cx| {
                range
                    .map(|i| {
                        let r = &rows[shown[i]];
                        let (map, hash) = (r.map, r.hash);
                        let this = this.clone();
                        let mut line = div()
                            .id(("frow", i))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_2()
                            .on_click(move |_, window, cx| {
                                this.update(cx, |v, cx| v.select(map, hash, window, cx))
                            })
                            .child(
                                div()
                                    .w(px(380.0))
                                    .overflow_hidden()
                                    .child(r.label.text.clone()),
                            )
                            .child(div().w(px(20.0)).child(if r.label.inferred {
                                inferred_badge().into_any_element()
                            } else {
                                div().into_any_element()
                            }))
                            .child(
                                div()
                                    .w(px(260.0))
                                    .overflow_hidden()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(r.label.key.clone().unwrap_or_default()),
                            )
                            .child(
                                div()
                                    .w(px(100.0))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("0x{hash:08X}")),
                            )
                            .child(div().w(px(90.0)).child(r.value.to_string()));
                        if r.changed() {
                            line = line.child(div().text_color(cx.theme().warning).child("changed"));
                        }
                        if selected == Some((map, hash)) {
                            line = line.bg(cx.theme().accent);
                        }
                        line
                    })
                    .collect()
            }
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let list = super::widgets::list_scrollbar(&self.scroll, list);

        let bar = div()
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(border)
            .child(div().w(px(300.0)).child(Input::new(&self.search)))
            .child({
                let b = Button::new("fl-changed")
                    .label("Changed this session")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.changed_only = !this.changed_only;
                        this.refilter(cx);
                    }));
                if self.changed_only { b.primary() } else { b }
            })
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(format!("{} of {} flags", shown.len(), rows.len())),
            )
            .child(div().flex_1())
            .child(div().text_sm().child("Value"))
            .child({
                let view = cx.entity().downgrade();
                wheel_number(&self.value, 0..=i64::from(i32::MAX), true, move |window, cx| {
                    let _ = view.update(cx, |v, cx| v.commit(false, window, cx));
                })
                .w(px(120.0))
            })
            .child(
                Button::new("fl-set")
                    .label("Set")
                    .on_click(cx.listener(|this, _, window, cx| this.commit(true, window, cx))),
            );
        let mut col = div().size_full().flex().flex_col().child(bar);
        if let Some(e) = &self.error {
            col = col.child(div().px_3().child(inline_error(cx, e.clone())));
        }
        col = col.child(
            div()
                .flex()
                .gap_3()
                .px_2()
                .h(px(24.0))
                .items_center()
                .text_xs()
                .text_color(muted)
                .child(div().w(px(380.0)).child("Name"))
                .child(div().w(px(20.0)))
                .child(div().w(px(260.0)).child("Original id"))
                .child(div().w(px(100.0)).child("Hash"))
                .child(div().w(px(90.0)).child("Value")),
        );
        col.child(list).into_any_element()
    }
}
