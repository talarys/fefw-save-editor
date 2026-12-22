//! The Flags page: a searchable, scrolling table of every flag with an inline value editor.
use std::rc::Rc;

use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, StatefulInteractiveElement,
    Styled, Subscription, Window, div, rems, uniform_list,
};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, IconName, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::component::button::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};

use super::shell::{AppModel, Page};
use super::widgets::{
    VALUE_WIDTH, empty_state, help_text, inferred_badge, inline_error, page, page_header,
    selectable_row, warning_tag, wheel_number,
};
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

const ID_COL: gpui_kit::Rems = rems(14.0);
const HASH_COL: gpui_kit::Rems = rems(7.0);
const VALUE_COL: gpui_kit::Rems = rems(6.0);
const STATE_COL: gpui_kit::Rems = rems(5.5);
/// The table keeps a readable width on wide windows instead of stretching.
const TABLE_MAX: gpui_kit::Rems = rems(72.0);

impl Render for FlagsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        if self.model.read(cx).state.is_none() {
            return page(cx)
                .child(empty_state(cx, IconName::FolderOpen, "No save open", "Open a save folder to edit flags."))
                .into_any_element();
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
                        let muted = cx.theme().muted_foreground;
                        selectable_row(cx, ("frow", i), selected == Some((map, hash)))
                            .h(rems(2.0))
                            .gap_3()
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_2()
                                    .child(div().min_w_0().truncate().child(r.label.text.clone()))
                                    .children(r.label.inferred.then(inferred_badge)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(ID_COL)
                                    .truncate()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(r.label.key.clone().unwrap_or_default()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(HASH_COL)
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("0x{hash:08X}")),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(VALUE_COL)
                                    .text_right()
                                    .child(r.value.to_string()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(STATE_COL)
                                    .children(r.changed().then(|| warning_tag("changed"))),
                            )
                            .on_click(move |_, window, cx| {
                                this.update(cx, |v, cx| v.select(map, hash, window, cx))
                            })
                    })
                    .collect()
            }
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0()
        .py_1();
        let list = super::widgets::list_scrollbar(&self.scroll, list);

        let toolbar = h_flex()
            .gap_3()
            .child(
                div().w(rems(20.0)).child(
                    Input::new(&self.search)
                        .prefix(Icon::new(IconName::Search).size_4().text_color(muted))
                        .cleanable(true),
                ),
            )
            .child(
                Button::new("fl-changed")
                    .small()
                    .outline()
                    .label("Changed this session")
                    .selected(self.changed_only)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.changed_only = !this.changed_only;
                        this.refilter(cx);
                    })),
            )
            .child(help_text(cx, format!("{} of {} flags", shown.len(), rows.len())));

        let sel_name = selected
            .and_then(|(m, h)| rows.iter().find(|r| r.map == m && r.hash == h))
            .map(|r| r.label.text.clone());
        let has_sel = sel_name.is_some();
        let editor = v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .when(!has_sel, |d| d.text_color(muted))
                            .child(sel_name.clone().unwrap_or_else(|| "Select a flag to edit its value".into())),
                    )
                    .child({
                        let view = cx.entity().downgrade();
                        wheel_number(&self.value, 0..=i64::from(i32::MAX), has_sel, move |window, cx| {
                            let _ = view.update(cx, |v, cx| v.commit(false, window, cx));
                        })
                        .w(VALUE_WIDTH * 1.5)
                    })
                    .child(
                        Button::new("fl-set")
                            .small()
                            .label("Set")
                            .disabled(!has_sel)
                            .on_click(cx.listener(|this, _, window, cx| this.commit(true, window, cx))),
                    ),
            )
            .children(self.error.clone().map(|e| inline_error(cx, e)));

        let head = |t: &'static str| div().text_xs().text_color(muted).child(t);
        let columns = h_flex()
            .flex_none()
            .gap_3()
            .px_2()
            .pb_1()
            .border_b_1()
            .border_color(border)
            .child(head("Name").flex_1())
            .child(head("Original id").flex_none().w(ID_COL))
            .child(head("Hash").flex_none().w(HASH_COL))
            .child(head("Value").flex_none().w(VALUE_COL).text_right())
            .child(div().flex_none().w(STATE_COL));

        let table = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .max_w(TABLE_MAX)
            .px_6()
            .py_4()
            .gap_3()
            .child(toolbar)
            .child(editor)
            .child(columns)
            .child(list);
        page(cx)
            .child(page_header(
                cx,
                "Flags",
                Some("Every story flag in the slot. Edit the value of the selected flag.".into()),
                div(),
            ))
            .child(table)
            .into_any_element()
    }
}
