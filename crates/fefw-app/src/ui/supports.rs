//! The Supports page: pairs with their level and points, the points editor and the
//! recorded conversations (view only).
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, div, rems, uniform_list,
};
use gpui_kit::component::button::{Button, ButtonGroup};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme, Icon, IconName, Selectable, Sizable, h_flex, v_flex};

use super::shell::{AppModel, Page};
use super::widgets::{
    LIST_WIDTH, VALUE_WIDTH, Width, content, empty_state, form_row, help_text, inferred_badge,
    inline_warning, page, page_header, readout, scroll_area, section, selectable_row,
    wheel_number,
};
use crate::model::search::Query;
use crate::model::state::AppState;
use crate::model::supports::{
    LETTERS, NO_TABLE_TEXT, SupportRow, SupportView, Talk, letter, set_level, set_points,
    support_rows,
};

pub struct SupportsView {
    model: Entity<AppModel>,
    search: Entity<InputState>,
    points: Entity<InputState>,
    synced: String,
    error: Option<String>,
    selected: Option<u32>,
    slot: Option<usize>,
    away: bool,
    scroll: gpui_kit::UniformListScrollHandle,
    _subs: Vec<Subscription>,
}

impl SupportsView {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search pairs"));
        let points = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe_in(&search, window, |_, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&points, window, |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.commit(false, window, cx);
                }
            }),
            cx.observe_in(&model, window, |this, _, window, cx| this.sync(window, cx)),
        ];
        SupportsView {
            model,
            search,
            points,
            synced: String::new(),
            error: None,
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

    fn data(&self, cx: &gpui_kit::App) -> Option<(usize, SupportView)> {
        self.model
            .read(cx)
            .state
            .as_ref()
            .map(|st| (st.slot, support_rows(&st.session, st.slot, &st.names)))
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.read(cx).page != Page::Supports {
            self.away = true;
            return;
        }
        let Some((slot, v)) = self.data(cx) else {
            return;
        };
        let mut force = std::mem::take(&mut self.away);
        if self.slot != Some(slot) {
            self.slot = Some(slot);
            self.selected = None;
            force = true;
        }
        if let Some(p) = self.selected
            && !v.rows.iter().chain(&v.unnamed).any(|r| r.pair == p)
        {
            self.selected = None;
            force = true;
        }
        let want = self
            .selected
            .and_then(|p| v.rows.iter().chain(&v.unnamed).find(|r| r.pair == p))
            .map(|r| r.points.to_string())
            .unwrap_or_default();
        if force || want != self.synced {
            self.points
                .update(cx, |i, cx| i.set_value(want.clone(), window, cx));
            self.synced = want;
            self.error = None;
        }
        cx.notify();
    }

    fn select(&mut self, pair: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(pair);
        self.synced = "\u{0}".into();
        self.sync(window, cx);
    }

    fn run(
        &mut self,
        f: impl FnOnce(&mut AppState, usize) -> Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.slot else { return };
        let r = self.model.update(cx, |m, cx| {
            let r = match m.state.as_mut() {
                Some(st) => f(st, slot),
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

    fn commit(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pair) = self.selected else { return };
        let text = self.points.read(cx).value().to_string();
        if !force && text == self.synced {
            return;
        }
        self.run(move |st, slot| set_points(st, slot, pair, &text), window, cx);
    }
}

fn pair_title(r: &SupportRow) -> String {
    if r.b.is_empty() {
        r.a.clone()
    } else {
        format!("{} \u{2013} {}", r.a, r.b)
    }
}

/// One conversation: rank and seen state in words, the inferred badge where it applies.
fn chip(t: &Talk) -> impl IntoElement {
    let text = format!("{} {}", t.rank, if t.seen { "seen" } else { "not seen" });
    let base = if t.seen {
        Tag::secondary().xsmall()
    } else {
        Tag::secondary().outline().xsmall()
    };
    h_flex()
        .gap_1()
        .child(base.child(text))
        .children(t.inferred.then(inferred_badge))
}

impl SupportsView {
    fn search_box(&self, cx: &Context<Self>) -> impl IntoElement {
        Input::new(&self.search)
            .prefix(Icon::new(IconName::Search).size_4().text_color(cx.theme().muted_foreground))
            .cleanable(true)
    }

    /// The points editor, level segments, conversations and notes for one pair.
    fn detail(&self, r: &SupportRow, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let pair = r.pair;
        let max = i64::from(fefw_save::supports::LEVEL_POINTS[4]);
        let weak = cx.entity().downgrade();
        let next = r
            .next_at
            .map_or("Maximum level".to_string(), |n| format!("Next level at {n} points"));
        let points = h_flex()
            .gap_2()
            .child(
                wheel_number(&self.points, 0..=max, true, move |window, cx| {
                    let _ = weak.update(cx, |v, cx| v.commit(false, window, cx));
                })
                .w(VALUE_WIDTH * 1.5),
            )
            .child(
                Button::new("sp-set")
                    .small()
                    .label("Set")
                    .on_click(cx.listener(|this, _, window, cx| this.commit(true, window, cx))),
            );
        let mut levels = ButtonGroup::new("sp-levels").small().outline();
        for (i, l) in LETTERS.iter().enumerate() {
            levels = levels.child(
                Button::new(("sp-lv", i))
                    .label(*l)
                    .selected(usize::from(r.level) - 1 == i)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run(move |st, slot| set_level(st, slot, pair, i as u8), window, cx)
                    })),
            );
        }
        let mut talks = section(cx, "Conversations (view only)");
        if r.talks.is_empty() {
            talks = talks.child(help_text(cx, "None known for this pair."));
        } else {
            talks = talks.child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .children(r.talks.iter().map(chip)),
            );
        }
        if r.names_inferred {
            talks = talks.footer("Conversation flags for this pair are inferred, not read from the game data.");
        }
        let mut status = h_flex().gap_2();
        if r.names_inferred {
            status = status.child(inferred_badge());
        }
        let body = content(Width::Wide)
            .child(
                section(cx, "Support")
                    .child(readout(cx, "Level", letter(r.level)))
                    .child(readout(cx, "Next level", next))
                    .child(form_row("Points", points).error(self.error.clone()))
                    .child(form_row("Set level", levels).help("Jumps to the first point of that level.")),
            )
            .child(talks);
        page(cx)
            .child(page_header(
                cx,
                pair_title(r),
                Some(format!("{} points \u{b7} level {}", r.points, letter(r.level)).into()),
                status,
            ))
            .child(scroll_area("support-detail").child(body))
            .into_any_element()
    }
}

impl Render for SupportsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((_, view)) = self.data(cx) else {
            return page(cx)
                .child(empty_state(cx, IconName::FolderOpen, "No save open", "Open a save folder to edit supports."))
                .into_any_element();
        };
        let q = Query::parse(&self.search.read(cx).value());
        if !view.table_found {
            let mut recorded = section(cx, "Recorded conversations");
            let mut n = 0;
            for r in view
                .recorded
                .iter()
                .filter(|r| q.words.iter().all(|w| r.search_text.to_lowercase().contains(w.as_str())))
            {
                n += 1;
                recorded = recorded.child(form_row(
                    format!("{} \u{2013} {}", r.a, r.b),
                    h_flex().flex_wrap().gap_2().children(r.talks.iter().map(chip)),
                ));
            }
            if n == 0 {
                recorded = recorded.child(help_text(cx, "No recorded conversations to show."));
            }
            let body = content(Width::Wide)
                .child(inline_warning(cx, NO_TABLE_TEXT))
                .child(div().max_w(rems(20.0)).child(self.search_box(cx)))
                .child(recorded);
            return page(cx)
                .child(page_header(cx, "Supports", None, div()))
                .child(scroll_area("support-recorded").child(body))
                .into_any_element();
        }
        let all: Vec<SupportRow> = view
            .rows
            .iter()
            .chain(view.unnamed.iter())
            .filter(|r| q.words.iter().all(|w| r.search_text.to_lowercase().contains(w.as_str())))
            .cloned()
            .collect();
        let selected = self.selected;
        let this = cx.entity();
        let count = all.len();
        let list = uniform_list("support-rows", count, {
            let rows = all.clone();
            move |range, _, cx| {
                range
                    .map(|i| {
                        let r = rows[i].clone();
                        let pair = r.pair;
                        let this = this.clone();
                        let muted = cx.theme().muted_foreground;
                        selectable_row(cx, ("srow", i), selected == Some(pair))
                            .h(rems(2.25))
                            .child(div().flex_1().min_w_0().truncate().child(pair_title(&r)))
                            .child(
                                div()
                                    .flex_none()
                                    .w(rems(1.5))
                                    .text_center()
                                    .text_color(muted)
                                    .child(letter(r.level)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(rems(3.0))
                                    .text_right()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(r.points.to_string()),
                            )
                            .on_click(move |_, window, cx| {
                                this.update(cx, |v, cx| v.select(pair, window, cx))
                            })
                    })
                    .collect()
            }
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0()
        .p_2();
        let list = super::widgets::list_scrollbar(&self.scroll, list);
        let list_pane = v_flex()
            .flex_none()
            .w(LIST_WIDTH * 1.4)
            .h_full()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_none()
                    .p_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(self.search_box(cx)),
            )
            .child(list)
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(help_text(cx, format!("{count} pairs"))),
            );
        let sel_row = selected
            .and_then(|p| view.rows.iter().chain(&view.unnamed).find(|r| r.pair == p));
        let right = match sel_row {
            Some(r) => self.detail(r, cx),
            None => page(cx)
                .child(empty_state(
                    cx,
                    IconName::Heart,
                    "No pair selected",
                    "Pick a pair in the list to edit its support points and see its conversations.",
                ))
                .into_any_element(),
        };
        h_flex()
            .items_stretch()
            .size_full()
            .bg(cx.theme().background)
            .child(list_pane)
            .child(div().flex_1().min_w_0().flex().flex_col().child(right))
            .into_any_element()
    }
}
