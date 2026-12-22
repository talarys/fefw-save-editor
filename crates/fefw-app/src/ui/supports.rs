//! The Supports page: pairs with their level and points, the points editor and the
//! recorded conversations (view only).
use gpui_kit::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px, uniform_list,
};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::ActiveTheme;

use super::shell::{AppModel, Page};
use super::widgets::{inferred_badge, inline_error, wheel_number};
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

fn chip(cx: &gpui_kit::App, t: &Talk) -> impl IntoElement {
    let text = format!("{} {}", t.rank, if t.seen { "seen" } else { "not seen" });
    let mut d = div().flex().gap_1().px_2().border_1().border_color(cx.theme().border).child(text);
    if !t.seen {
        d = d.text_color(cx.theme().muted_foreground);
    }
    if t.inferred {
        d = d.child(inferred_badge());
    }
    d
}

impl Render for SupportsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let Some((_, view)) = self.data(cx) else {
            return div().p_4().child("No save is open").into_any_element();
        };
        if !view.table_found {
            let q = Query::parse(&self.search.read(cx).value());
            let mut col = div().p_4().flex().flex_col().gap_2().child(NO_TABLE_TEXT);
            col = col.child(div().w(px(260.0)).child(Input::new(&self.search)));
            for r in view
                .recorded
                .iter()
                .filter(|r| q.words.iter().all(|w| r.search_text.to_lowercase().contains(w.as_str())))
            {
                let mut line = div()
                    .flex()
                    .gap_2()
                    .child(div().w(px(300.0)).child(format!("{} \u{2013} {}", r.a, r.b)));
                for t in &r.talks {
                    line = line.child(chip(cx, t));
                }
                col = col.child(line);
            }
            return col.into_any_element();
        }
        let q = Query::parse(&self.search.read(cx).value());
        let all: Vec<SupportRow> = view
            .rows
            .iter()
            .chain(view.unnamed.iter())
            .filter(|r| q.words.iter().all(|w| r.search_text.to_lowercase().contains(w.as_str())))
            .cloned()
            .collect();
        let selected = self.selected;
        let this = cx.entity();
        let list = uniform_list("support-rows", all.len(), {
            let rows = all.clone();
            move |range, _, cx| {
                range
                    .map(|i| {
                        let r = rows[i].clone();
                        let pair = r.pair;
                        let this = this.clone();
                        let next = r
                            .next_at
                            .map_or("max".to_string(), |n| format!("next at {n}"));
                        let mut row = div()
                            .id(("srow", i))
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_2()
                            .on_click(move |_, window, cx| {
                                this.update(cx, |v, cx| v.select(pair, window, cx))
                            })
                            .child(div().w(px(380.0)).child(pair_title(&r)))
                            .child(div().w(px(30.0)).child(letter(r.level)))
                            .child(div().w(px(60.0)).child(r.points.to_string()))
                            .child(div().text_color(cx.theme().muted_foreground).child(next));
                        if selected == Some(pair) {
                            row = row.bg(cx.theme().accent);
                        }
                        row
                    })
                    .collect()
            }
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let list = super::widgets::list_scrollbar(&self.scroll, list);

        let sel_row = selected.and_then(|p| view.rows.iter().chain(&view.unnamed).find(|r| r.pair == p));
        let mut side = div()
            .w(px(360.0))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .border_l_1()
            .border_color(border);
        match sel_row {
            None => side = side.child(div().text_color(muted).child("Select a pair")),
            Some(r) => {
                side = side
                    .child(div().text_lg().child(pair_title(r)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child("Points")
                            .child({
                                let view = cx.entity().downgrade();
                                let max = i64::from(fefw_save::supports::LEVEL_POINTS[4]);
                                wheel_number(&self.points, 0..=max, true, move |window, cx| {
                                    let _ = view.update(cx, |v, cx| v.commit(false, window, cx));
                                })
                                .w(px(90.0))
                            })
                            .child(
                                Button::new("sp-set")
                                    .label("Set")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.commit(true, window, cx)
                                    })),
                            ),
                    );
                let pair = r.pair;
                let mut lv = div().flex().gap_1();
                for (i, l) in LETTERS.iter().enumerate() {
                    let on = usize::from(r.level) - 1 == i;
                    let b = Button::new(("sp-lv", i)).label(*l).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.run(
                                move |st, slot| set_level(st, slot, pair, i as u8),
                                window,
                                cx,
                            )
                        },
                    ));
                    lv = lv.child(if on { b.primary() } else { b });
                }
                side = side.child(lv);
                if let Some(e) = &self.error {
                    side = side.child(inline_error(cx, e.clone()));
                }
                side = side.child(div().text_sm().text_color(muted).child("Conversations (view only)"));
                if r.talks.is_empty() {
                    side = side.child(div().text_color(muted).child("None known for this pair"));
                }
                let mut chips = div().flex().flex_wrap().gap_1();
                for t in &r.talks {
                    chips = chips.child(chip(cx, t));
                }
                side = side.child(chips);
                if r.names_inferred {
                    side = side.child(div().text_xs().text_color(muted).child(
                        "Conversation flags for this pair are inferred, not read from the game data.",
                    ));
                }
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .border_b_1()
                    .border_color(border)
                    .child(div().w(px(260.0)).child(Input::new(&self.search))),
            )
            .child(div().flex_1().min_h_0().flex().child(list).child(side))
            .into_any_element()
    }
}
