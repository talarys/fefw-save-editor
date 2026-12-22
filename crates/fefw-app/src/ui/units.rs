//! The Units page: a searchable list and the detail of the selected unit.
use std::rc::Rc;

use fefw_data::Category;
use gpui_kit::{
    App, AppContext, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme, Disableable};

use super::picker::{OnPick, PickerView};
use super::shell::{AppModel, Page};
use super::widgets::{inferred_badge, inline_error};
use crate::model::search::{Picker, Query, shown};
use crate::model::stats::{clamp_stat, points_line, slider_range};
use crate::model::state::AppState;
use crate::model::units::{
    self as m, DUPLICATE, READ_ONLY, STAT_NAMES, UnitDetail, UnitRow, unit_detail, unit_rows,
};

const LEVEL: usize = 0;
const EXP: usize = 1;
const STAT0: usize = 2;
const FIELDS: usize = STAT0 + 9;
/// HP full width on top, then the user's pairs (indices into `STAT_NAMES`).
const STAT_ROWS: [&[usize]; 5] = [&[0], &[1, 2], &[3, 4], &[6, 7], &[8, 5]];
/// Shift+arrow moves a stat by this much.
const NUDGE: i32 = 5;

struct Field {
    input: Entity<InputState>,
    /// The text last written from the state; a different text is the user's uncommitted typing.
    synced: String,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Items,
    Classes,
    Skills,
}

pub struct UnitsView {
    model: Entity<AppModel>,
    search: Entity<InputState>,
    fields: Vec<Field>,
    sliders: Vec<Entity<SliderState>>,
    /// The unit shown: slot and person, never an offset.
    target: Option<(usize, u32)>,
    tab: Tab,
    notice: Option<String>,
    away: bool,
    _subs: Vec<Subscription>,
}

fn values(d: &UnitDetail) -> Vec<String> {
    let mut v = vec![d.level.to_string(), d.exp_in_level.to_string()];
    v.extend(d.stats.iter().map(i16::to_string));
    v
}

impl UnitsView {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search units"));
        let mut subs = vec![
            cx.subscribe_in(&search, window, |_, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.observe_in(&model, window, |this, _, window, cx| {
                this.sync(false, window, cx)
            }),
        ];
        let mut fields = Vec::new();
        for idx in 0..FIELDS {
            let input = cx.new(|cx| InputState::new(window, cx));
            subs.push(
                cx.subscribe_in(&input, window, move |this, _, e: &InputEvent, window, cx| {
                    if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.commit(idx, false, window, cx);
                    }
                }),
            );
            fields.push(Field {
                input,
                synced: String::new(),
                error: None,
            });
        }
        let mut sliders = Vec::new();
        for i in 0..9 {
            let s = cx.new(|_| SliderState::new().min(0.0).max(99.0).step(1.0));
            subs.push(
                cx.subscribe_in(&s, window, move |this, _, e: &SliderEvent, window, cx| {
                    match e {
                        SliderEvent::Change(v) => this.slider_moved(i, v.start(), window, cx),
                        SliderEvent::Release(v) => {
                            this.commit_stat(i, v.start().round() as i32, window, cx)
                        }
                    }
                }),
            );
            sliders.push(s);
        }
        UnitsView {
            model,
            search,
            fields,
            sliders,
            target: None,
            tab: Tab::Items,
            notice: None,
            away: true,
            _subs: subs,
        }
    }

    fn with_state<R>(&self, cx: &App, f: impl FnOnce(&AppState) -> R) -> Option<R> {
        self.model.read(cx).state.as_ref().map(f)
    }

    /// Re-reads the shown unit into the fields. A field is rewritten only when the state's value
    /// changed (or `force`), so typing in progress survives unrelated redraws.
    fn sync(&mut self, mut force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.read(cx).page != Page::Units {
            self.away = true;
            return;
        }
        if self.away {
            force = true;
            self.away = false;
        }
        let Some((slot, rows)) = self.with_state(cx, |st| (st.slot, unit_rows(st, st.slot)))
        else {
            self.target = None;
            return;
        };
        let keep = self
            .target
            .filter(|&(s, p)| s == slot && rows.iter().any(|r| r.person == p));
        let target = keep.or_else(|| rows.first().map(|r| (slot, r.person)));
        if target != self.target {
            force = true;
            self.notice = None;
        }
        self.target = target;
        let detail = target.and_then(|(s, p)| self.with_state(cx, |st| unit_detail(st, s, p)).flatten());
        if let Some(d) = &detail {
            for (i, v) in values(d).into_iter().enumerate() {
                let f = &mut self.fields[i];
                if force || f.synced != v {
                    f.input
                        .update(cx, |inp, cx| inp.set_value(v.clone(), window, cx));
                    f.synced = v;
                    f.error = None;
                }
                f.input
                    .update(cx, |inp, cx| inp.set_disabled(d.read_only, cx));
            }
            for (i, sl) in self.sliders.iter().enumerate() {
                let stored = d.stats[i];
                let (lo, hi) = slider_range(d.level, stored);
                sl.update(cx, |s, cx| {
                    s.set_max(f32::from(hi), window, cx);
                    s.set_min(f32::from(lo), window, cx);
                    s.set_value(f32::from(stored), window, cx);
                });
            }
        }
        cx.notify();
    }

    fn select(&mut self, person: u32, window: &mut Window, cx: &mut Context<Self>) {
        let slot = self.with_state(cx, |st| st.slot).unwrap_or(0);
        self.target = Some((slot, person));
        self.sync(true, window, cx);
    }

    /// Applies the typed text of one field to the unit it was typed for.
    fn commit(&mut self, idx: usize, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((slot, person)) = self.target else {
            return;
        };
        let text = self.fields[idx].input.read(cx).value().to_string();
        if !force && text == self.fields[idx].synced {
            self.fields[idx].error = None;
            return;
        }
        let r = self.model.update(cx, |model, cx| {
            let Some(st) = model.state.as_mut() else {
                return Err("No save is open".to_string());
            };
            let r = match idx {
                LEVEL => m::set_level(st, slot, person, &text),
                EXP => m::set_exp_in_level(st, slot, person, &text),
                i => m::parse_stat(&text)
                    .and_then(|v| m::set_stat(st, slot, person, i - STAT0, v)),
            };
            cx.notify();
            r
        });
        match r {
            Ok(()) => {
                self.fields[idx].error = None;
                self.fields[idx].synced = String::new(); // rewrite with the stored value
            }
            Err(e) => self.fields[idx].error = Some(e),
        }
        self.sync(false, window, cx);
    }

    /// The shown unit's stats, level and point limit.
    fn stat_context(&self, cx: &App) -> Option<([i16; 9], u8, Option<u32>)> {
        let (slot, person) = self.target?;
        self.with_state(cx, |st| {
            unit_detail(st, slot, person).map(|d| (d.stats, d.level, d.budget))
        })
        .flatten()
    }

    /// While dragging: keep the thumb where the rules allow (display only, nothing is written).
    fn slider_moved(&mut self, i: usize, raw: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some((stats, level, budget)) = self.stat_context(cx) else {
            return;
        };
        let want = raw.round() as i32;
        let c = clamp_stat(&stats, i, want, level, budget);
        if i32::from(c) != want {
            self.sliders[i].update(cx, |s, cx| s.set_value(f32::from(c), window, cx));
        }
        let text = c.to_string();
        let f = &mut self.fields[STAT0 + i];
        f.input.update(cx, |inp, cx| inp.set_value(text.clone(), window, cx));
        f.synced = text;
        f.error = None;
        cx.notify();
    }

    /// Writes one stat (slider release, keyboard step): the value is clamped to what the rules
    /// accept, then goes through `set_stat`, so one call is one undo step.
    fn commit_stat(&mut self, i: usize, raw: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some((slot, person)) = self.target else {
            return;
        };
        let Some((stats, level, budget)) = self.stat_context(cx) else {
            return;
        };
        let value = i32::from(clamp_stat(&stats, i, raw, level, budget));
        let r = self.model.update(cx, |model, cx| {
            let Some(st) = model.state.as_mut() else {
                return Err("No save is open".to_string());
            };
            let r = m::set_stat(st, slot, person, i, value);
            cx.notify();
            r
        });
        self.fields[STAT0 + i].synced = String::new(); // rewrite with the stored value
        self.sync(false, window, cx);
        self.fields[STAT0 + i].error = r.err();
        cx.notify();
    }

    fn nudge(&mut self, i: usize, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some((stats, ..)) = self.stat_context(cx) else {
            return;
        };
        self.commit_stat(i, i32::from(stats[i]) + delta, window, cx);
    }

    fn act(
        &mut self,
        f: impl FnOnce(&mut AppState, usize, u32) -> Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        let Some((slot, person)) = self.target else {
            return;
        };
        let r = self.model.update(cx, |model, cx| {
            let r = match model.state.as_mut() {
                Some(st) => f(st, slot, person),
                None => Err("No save is open".to_string()),
            };
            cx.notify();
            r
        });
        self.notice = r.err();
        cx.notify();
    }

    fn pick(
        &mut self,
        title: &str,
        picker: Picker,
        apply: impl Fn(&mut AppState, usize, u32, u32) -> Result<(), String> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((slot, person)) = self.target else {
            return;
        };
        let model = self.model.clone();
        let m2 = model.clone();
        let on_pick: OnPick = Rc::new(move |id, _q, _w, cx| {
            m2.update(cx, |model, cx| {
                let r = match model.state.as_mut() {
                    Some(st) => apply(st, slot, person, id),
                    None => Err("No save is open".to_string()),
                };
                cx.notify();
                r
            })
        });
        PickerView::open(window, cx, model, title, picker, None, on_pick);
    }

    fn field_row(&self, idx: usize, label: &str, cx: &Context<Self>) -> impl IntoElement {
        let f = &self.fields[idx];
        let mut col = div().flex().flex_col().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(56.0)).child(label.to_string()))
                .child(div().w(px(90.0)).child(Input::new(&f.input))),
        );
        if let Some(e) = &f.error {
            col = col.child(inline_error(cx, e.clone()));
        }
        col
    }

    fn stat_cell(&self, i: usize, d: &UnitDetail, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let f = &self.fields[STAT0 + i];
        let stored = d.stats[i];
        let warn = cx.theme().warning;
        let tag = if stored < 0 {
            Some("below 0 (stored)")
        } else if i32::from(stored) > i32::from(d.level) {
            Some("above level")
        } else {
            None
        };
        let slider = div()
            .id(("stat-slider", i))
            .flex_1()
            .min_w_0()
            .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if !k.modifiers.shift || k.modifiers.control || k.modifiers.alt {
                    return;
                }
                let delta = match k.key.as_str() {
                    "left" | "down" => -NUDGE,
                    "right" | "up" => NUDGE,
                    _ => return,
                };
                cx.stop_propagation();
                this.nudge(i, delta, window, cx);
            }))
            .child(Slider::new(&self.sliders[i]).horizontal().disabled(d.read_only));
        let mut col = div().flex().flex_col().flex_1().min_w_0().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(40.0)).child(STAT_NAMES[i]))
                .child(slider)
                .child(div().w(px(70.0)).child(Input::new(&f.input))),
        );
        if let Some(t) = tag {
            col = col.child(div().pl(px(48.0)).text_xs().text_color(warn).child(t));
        }
        if let Some(e) = &f.error {
            col = col.child(inline_error(cx, e.clone()));
        }
        col.into_any_element()
    }

    fn list(&self, rows: &[UnitRow], selected: Option<u32>, cx: &mut Context<Self>) -> impl IntoElement {
        let q = Query::parse(&self.search.read(cx).value());
        let mut col = div()
            .id("unit-list")
            .flex()
            .flex_col()
            .gap_1()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for r in rows {
            if !q.words.iter().all(|w| {
                r.search_text.to_lowercase().contains(w.as_str())
                    || format!("{:08x}", r.person).contains(w.trim_start_matches("0x"))
            }) {
                continue;
            }
            let person = r.person;
            let mut text = format!("{}  Lv {}", shown(&r.name), r.level);
            if r.withdrawn {
                text.push_str("  (withdrawn)");
            }
            let b = Button::new(("unit", person as usize))
                .label(text)
                .on_click(cx.listener(move |this, _, window, cx| this.select(person, window, cx)));
            let b = if selected == Some(person) { b.primary() } else { b };
            col = col.child(div().flex().items_center().gap_1().child(b).children(
                r.name.inferred.then(inferred_badge),
            ));
        }
        col
    }

    fn tab_button(&self, id: &'static str, label: &'static str, t: Tab, cx: &mut Context<Self>) -> Button {
        let b = Button::new(id)
            .label(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tab = t;
                cx.notify();
            }));
        if self.tab == t { b.primary() } else { b }
    }

    fn items_tab(&self, d: &UnitDetail, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let muted = cx.theme().muted_foreground;
        let ro = d.read_only;
        let mut col = div().flex().flex_col().gap_1();
        for (i, it) in d.items.iter().enumerate() {
            let kind = it.kind;
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(380.0)).child(shown(&it.name)))
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(format!("{:08x}{}", it.id, if it.magic { " (kept)" } else { "" })),
                )
                .child(
                    Button::new(("item-change", i))
                        .label("Change")
                        .disabled(ro)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.pick(
                                "Change item",
                                Picker {
                                    cat: Category::Item,
                                    kind,
                                    any_type: false,
                                },
                                move |st, s, p, id| m::set_item(st, s, p, i, id),
                                window,
                                cx,
                            )
                        })),
                )
                .child(
                    Button::new(("item-remove", i))
                        .label("Remove")
                        .disabled(ro)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.act(|st, s, p| m::remove_item(st, s, p, i), cx)
                        })),
                );
            if it.forge > 0 {
                row = row.child(div().text_xs().text_color(muted).child(format!("forge +{}", it.forge)));
            }
            col = col.child(row);
        }
        col.child(
            Button::new("item-add")
                .label("Add item")
                .disabled(ro)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.pick(
                        "Add item",
                        Picker {
                            cat: Category::Item,
                            kind: None,
                            any_type: true,
                        },
                        m::add_item,
                        window,
                        cx,
                    )
                })),
        )
        .into_any_element()
    }

    fn classes_tab(&self, d: &UnitDetail, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let muted = cx.theme().muted_foreground;
        let ro = d.read_only;
        let mut col = div().flex().flex_col().gap_1().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(format!("Class: {}", shown(&d.class)))
                .children(d.class.inferred.then(inferred_badge))
                .child(
                    Button::new("class-change")
                        .label("Change class")
                        .disabled(ro)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.pick(
                                "Change class",
                                Picker {
                                    cat: Category::Class,
                                    kind: None,
                                    any_type: true,
                                },
                                m::set_class,
                                window,
                                cx,
                            )
                        })),
                ),
        );
        col = col.child(
            div()
                .text_xs()
                .text_color(muted)
                .child("Changing class does not change weapons or class skills."),
        );
        for (name, id, a, b) in &d.classes {
            col = col.child(div().text_sm().child(format!(
                "{}  {:08x}  ({a}, {b})",
                shown(name),
                id
            )));
        }
        col.into_any_element()
    }

    fn skills_tab(&self, d: &UnitDetail, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let ro = d.read_only;
        let mut col = div().flex().flex_col().gap_2();
        for (li, list) in d.skill_lists.iter().enumerate() {
            let ids: Vec<u32> = list.iter().map(|(id, _)| *id).collect();
            let mut chips = div().flex().flex_wrap().gap_1();
            for (si, (_, label)) in list.iter().enumerate() {
                let ids = ids.clone();
                chips = chips.child(
                    Button::new(("skill", li * 10_000 + si))
                        .label(format!("{} \u{d7}", shown(label)))
                        .disabled(ro)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut v = ids.clone();
                            v.remove(si);
                            this.act(move |st, s, p| m::set_skill_list(st, s, p, li, v), cx)
                        })),
                );
            }
            let ids2 = ids.clone();
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(format!("Skill list {}", li + 1))
                    .child(chips)
                    .child(
                        Button::new(("skill-add", li))
                            .label("Add skill")
                            .disabled(ro)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let ids = ids2.clone();
                                this.pick(
                                    "Add skill",
                                    Picker {
                                        cat: Category::Skill,
                                        kind: None,
                                        any_type: true,
                                    },
                                    move |st, s, p, id| {
                                        let mut v = ids.clone();
                                        v.push(id);
                                        m::set_skill_list(st, s, p, li, v)
                                    },
                                    window,
                                    cx,
                                )
                            })),
                    ),
            );
        }
        col.into_any_element()
    }

    fn detail(&mut self, d: &UnitDetail, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let muted = cx.theme().muted_foreground;
        let mut col = div().flex().flex_col().gap_2().p_2();
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_lg()
                .child(shown(&d.name))
                .children(d.name.inferred.then(inferred_badge))
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(format!("{}  {:08x}", shown(&d.class), d.person)),
                ),
        );
        if d.duplicate {
            col = col.child(div().text_color(cx.theme().warning).child(DUPLICATE));
        } else if d.read_only {
            col = col.child(div().text_color(cx.theme().warning).child(READ_ONLY));
        }
        if let Some(n) = &self.notice {
            col = col.child(inline_error(cx, n.clone()));
        }
        col = col.child(
            div()
                .flex()
                .gap_4()
                .child(self.field_row(LEVEL, "Level", cx))
                .child(self.field_row(EXP, "EXP", cx))
                .child(div().text_sm().text_color(muted).child(format!("Max HP {}", d.max_hp))),
        );
        if d.exp_mismatch {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(cx.theme().warning)
                    .child("Level changed: EXP no longer matches. Set EXP in level (0-99) above, then")
                    .child(
                        Button::new("exp-set")
                            .label("Set")
                            .disabled(d.read_only)
                            .on_click(cx.listener(|this, _, window, cx| this.commit(EXP, true, window, cx))),
                    ),
            );
        }
        let budget = self.with_state(cx, |st| st.budget).unwrap_or_default();
        let (line, over) = points_line(d.points, d.level, budget);
        let mut grid = div().flex().flex_col().gap_1();
        for (n, row) in STAT_ROWS.iter().enumerate() {
            let mut r = div().flex().gap_4();
            for &i in *row {
                r = r.child(self.stat_cell(i, d, cx));
            }
            if n == STAT_ROWS.len() - 1 {
                let can_reset = !d.read_only && d.baseline.is_some_and(|b| b != d.stats);
                r = r.child(
                    Button::new("stats-reset")
                        .label("Reset to loaded")
                        .disabled(!can_reset)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.act(m::reset_stats, cx)
                        })),
                );
            }
            grid = grid.child(r);
        }
        col = col
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_lg().child("Stats"))
                    .child(div().text_color(if over { cx.theme().danger } else { muted }).child(line)),
            )
            .child(grid)
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("Stats are gains on top of class and personal bases."),
            )
            .child(div().text_xs().text_color(muted).child(match d.growth_seed {
                Some(s) => format!("Growth seed {s:08x} (read-only)"),
                None => "Growth seed: none (read-only)".to_string(),
            }))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(self.tab_button("tab-items", "Items", Tab::Items, cx))
                    .child(self.tab_button("tab-classes", "Classes", Tab::Classes, cx))
                    .child(self.tab_button("tab-skills", "Skills", Tab::Skills, cx)),
            );
        col = col.child(match self.tab {
            Tab::Items => self.items_tab(d, cx),
            Tab::Classes => self.classes_tab(d, cx),
            Tab::Skills => self.skills_tab(d, cx),
        });
        div()
            .id("unit-detail")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(col)
            .into_any_element()
    }
}

impl Render for UnitsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let border = cx.theme().border;
        let Some(rows) = self.with_state(cx, |st| unit_rows(st, st.slot)) else {
            return div().p_4().child("No save is open").into_any_element();
        };
        let selected = self.target.map(|t| t.1);
        let detail = self
            .target
            .and_then(|(s, p)| self.with_state(cx, |st| unit_detail(st, s, p)).flatten());
        let left = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .w(px(300.0))
            .h_full()
            .border_r_1()
            .border_color(border)
            .child(Input::new(&self.search))
            .child(self.list(&rows, selected, cx));
        let right = match detail {
            Some(d) => self.detail(&d, cx),
            None => div()
                .p_4()
                .child(SharedString::from("No unit selected"))
                .into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .child(left)
            .child(div().flex_1().min_w_0().flex().flex_col().child(right))
            .into_any_element()
    }
}
