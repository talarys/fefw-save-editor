//! The Units page (reference page for the others): a searchable unit list on the left, the
//! selected unit's detail on the right, built from `super::widgets`.
use std::rc::Rc;

use fefw_data::Category;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::tab::{Tab as TabItem, TabBar};
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Rems, Render, StatefulInteractiveElement, Styled, Subscription, Window, div,
    rems,
};

use super::picker::{OnPick, PickerView};
use super::shell::{AppModel, Page};
use super::widgets::{
    FormRow, VALUE_WIDTH, LIST_WIDTH, wheel_number, Width, content, empty_state, form_row, help_text,
    inferred_badge, inline_error, inline_warning, page, page_header, scroll_area,
    section, selectable_row, tag, warning_tag,
};
use crate::model::search::{Picker, Query, shown};
use crate::model::stats::{clamp_stat, points_line, slider_range};
use crate::model::state::AppState;
use fefw_save::session::LEVEL_MAX;
use crate::model::units::{
    self as m, DUPLICATE, READ_ONLY, STAT_NAMES, UnitDetail, UnitRow, unit_detail, unit_rows,
};

const LEVEL: usize = 0;
const EXP: usize = 1;
const STAT0: usize = 2;
const FIELDS: usize = STAT0 + 9;
/// HP full width on top, then the user's pairs (indices into `STAT_NAMES`).
const STAT_ROWS: [&[usize]; 5] = [&[0], &[1, 2], &[3, 4], &[6, 7], &[8, 5]];
/// Width of the stat name lane (fits "HP", "Str", ... at every zoom).
const STAT_LABEL_WIDTH: Rems = Rems(2.5);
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

    /// Ctrl+F on this page.
    pub fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.focus(window, cx));
    }

    /// The rows that match the search, in list order.
    fn visible_rows(&self, rows: Vec<UnitRow>, cx: &App) -> Vec<UnitRow> {
        let q = Query::parse(&self.search.read(cx).value());
        rows.into_iter()
            .filter(|r| {
                q.words.iter().all(|w| {
                    r.search_text.to_lowercase().contains(w.as_str())
                        || format!("{:08x}", r.person).contains(w.trim_start_matches("0x"))
                })
            })
            .collect()
    }

    /// Up/Down while the search box (or the list) has focus moves the selection.
    fn step_selection(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rows) = self.with_state(cx, |st| unit_rows(st, st.slot)) else {
            return;
        };
        let rows = self.visible_rows(rows, cx);
        if rows.is_empty() {
            return;
        }
        let cur = self
            .target
            .and_then(|(_, p)| rows.iter().position(|r| r.person == p));
        let next = match cur {
            Some(i) => (i as isize + delta).clamp(0, rows.len() as isize - 1) as usize,
            None => 0,
        };
        self.select(rows[next].person, window, cx);
    }

    /// A number box of the shown unit: typed values commit on Enter or leaving the box, the
    /// mouse wheel steps it within `range` (see `widgets::wheel_number`).
    fn number_box(
        &self,
        idx: usize,
        range: std::ops::RangeInclusive<i64>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let view = cx.entity().downgrade();
        wheel_number(&self.fields[idx].input, range, enabled, move |window, cx| {
            let _ = view.update(cx, |v, cx| v.commit(idx, false, window, cx));
        })
        .flex_none()
        .w(VALUE_WIDTH)
    }

    /// Level and EXP in level on one row; changing the level keeps the EXP in level.
    fn level_row(&self, d: &UnitDetail, cx: &mut Context<Self>) -> FormRow {
        let on = !d.read_only;
        let control = h_flex()
            .gap_3()
            .child(self.number_box(LEVEL, 1..=i64::from(LEVEL_MAX), on, cx))
            .child(div().pl_3().text_sm().child("EXP in level"))
            .child(self.number_box(EXP, 0..=99, on, cx));
        let errors = [LEVEL, EXP].map(|i| self.fields[i].error.clone());
        let [a, b] = errors;
        form_row("Level", control)
            .label_width(rems(3.0))
            .help("EXP 0 to 99; 100 EXP is one level. Changing the level keeps the EXP in level.")
            .error(a)
            .error(b)
    }

    /// One stat: name, a slider bounded by its column, and the number box on a fixed lane.
    fn stat_cell(&self, i: usize, d: &UnitDetail, cx: &mut Context<Self>) -> AnyElement {
        let f = &self.fields[STAT0 + i];
        let stored = d.stats[i];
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
            .child(
                Slider::new(&self.sliders[i])
                    .horizontal()
                    .accessibility_label(STAT_NAMES[i])
                    .disabled(d.read_only),
            );
        let notes = tag
            .map(|t| warning_tag(t).into_any_element())
            .into_iter()
            .chain(f.error.clone().map(|e| inline_error(cx, e).into_any_element()))
            .collect::<Vec<_>>();
        v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .gap_3()
                    .child(div().flex_none().w(STAT_LABEL_WIDTH).text_sm().child(STAT_NAMES[i]))
                    .child(slider)
                    .child({
                        let (lo, hi) = slider_range(d.level, stored);
                        self.number_box(STAT0 + i, i64::from(lo)..=i64::from(hi), !d.read_only, cx)
                    }),
            )
            .when(!notes.is_empty(), |c| {
                c.child(
                    h_flex()
                        .gap_2()
                        // Under the slider: label lane plus the row gap.
                        .pl(STAT_LABEL_WIDTH + rems(0.75))
                        .children(notes),
                )
            })
            .into_any_element()
    }

    fn list(&self, rows: Vec<UnitRow>, selected: Option<u32>, cx: &mut Context<Self>) -> AnyElement {
        let total = rows.len();
        let rows = self.visible_rows(rows, cx);
        let muted = cx.theme().muted_foreground;
        let shown_n = rows.len();
        let mut col = v_flex().gap_0p5().p_2();
        for r in rows {
            let person = r.person;
            let name = div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(r.withdrawn, |d| d.text_color(muted))
                .child(shown(&r.name));
            col = col.child(
                selectable_row(cx, ("unit", person as usize), selected == Some(person))
                    .child(name)
                    .children(r.name.inferred.then(inferred_badge))
                    .children(r.withdrawn.then(|| tag("withdrawn")))
                    .child(
                        div()
                            .flex_none()
                            .w(rems(3.0))
                            .text_right()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("Lv {}", r.level)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.select(person, window, cx))),
            );
        }
        if shown_n == 0 {
            col = col.child(div().p_2().child(help_text(cx, "No units match the search.")));
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .child(scroll_area("unit-list").child(col))
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(help_text(
                        cx,
                        if shown_n == total {
                            format!("{total} units")
                        } else {
                            format!("{shown_n} of {total} units")
                        },
                    )),
            )
            .into_any_element()
    }

    fn items_tab(&self, d: &UnitDetail, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let ro = d.read_only;
        let mut table = v_flex()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(border)
            .bg(cx.theme().group_box);
        let n = d.items.len();
        for (i, it) in d.items.iter().enumerate() {
            let kind = it.kind;
            table = table.child(
                h_flex()
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .when(i + 1 < n, |r| r.border_b_1().border_color(border))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .text_sm()
                            .child(div().min_w_0().truncate().child(shown(&it.name)))
                            .children(it.name.inferred.then(inferred_badge)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(rems(4.0))
                            .children((it.forge > 0).then(|| tag(format!("forge +{}", it.forge)))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(rems(5.5))
                            .text_xs()
                            .font_family("monospace")
                            .text_color(muted)
                            .child(format!("{:08x}{}", it.id, if it.magic { " kept" } else { "" })),
                    )
                    .child(
                        Button::new(("item-change", i))
                            .small()
                            .outline()
                            .label("Change\u{2026}")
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
                            .small()
                            .ghost()
                            .label("Remove")
                            .disabled(ro)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.act(|st, s, p| m::remove_item(st, s, p, i), cx)
                            })),
                    ),
            );
        }
        if n == 0 {
            table = table.child(div().p_3().child(help_text(cx, "No items.")));
        }
        v_flex()
            .gap_3()
            .child(table)
            .child(
                h_flex().child(
                    Button::new("item-add")
                        .small()
                        .icon(IconName::Plus)
                        .label("Add item\u{2026}")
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
                ),
            )
            .into_any_element()
    }

    fn classes_tab(&self, d: &UnitDetail, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let ro = d.read_only;
        let mut history = v_flex().gap_1();
        for (name, id, a, b) in &d.classes {
            history = history.child(
                h_flex()
                    .gap_3()
                    .text_sm()
                    .child(div().flex_1().min_w_0().truncate().child(shown(name)))
                    .child(
                        div()
                            .flex_none()
                            .w(rems(6.5))
                            .text_xs()
                            .font_family("monospace")
                            .text_color(muted)
                            .child(format!("{id:08x}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(rems(5.0))
                            .text_right()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("{a}, {b}")),
                    ),
            );
        }
        section(cx, "Class")
            .child(
                form_row(
                    "Current class",
                    h_flex()
                        .gap_3()
                        .child(div().text_sm().child(shown(&d.class)))
                        .children(d.class.inferred.then(inferred_badge))
                        .child(
                            Button::new("class-change")
                                .small()
                                .outline()
                                .label("Change class\u{2026}")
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
                )
                .help("Changing class does not change weapons or class skills."),
            )
            .child(form_row("Class list", history).help("Read-only."))
            .into_any_element()
    }

    fn skills_tab(&self, d: &UnitDetail, cx: &mut Context<Self>) -> AnyElement {
        let ro = d.read_only;
        let mut card = section(cx, "Skills");
        for (li, list) in d.skill_lists.iter().enumerate() {
            let ids: Vec<u32> = list.iter().map(|(id, _)| *id).collect();
            let mut chips = h_flex().flex_wrap().gap_2();
            for (si, (_, label)) in list.iter().enumerate() {
                let ids = ids.clone();
                let name = shown(label);
                chips = chips.child(
                    Button::new(("skill", li * 10_000 + si))
                        .small()
                        .outline()
                        .icon(IconName::Close)
                        .label(name.clone())
                        .tooltip(format!("Remove {name}"))
                        .disabled(ro)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut v = ids.clone();
                            v.remove(si);
                            this.act(move |st, s, p| m::set_skill_list(st, s, p, li, v), cx)
                        })),
                );
            }
            let ids2 = ids.clone();
            chips = chips.child(
                Button::new(("skill-add", li))
                    .small()
                    .ghost()
                    .icon(IconName::Plus)
                    .label("Add skill\u{2026}")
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
            );
            card = card.child(form_row(format!("Skill list {}", li + 1), chips));
        }
        card.into_any_element()
    }

    fn stats_section(&self, d: &UnitDetail, cx: &mut Context<Self>) -> AnyElement {
        let budget = self.with_state(cx, |st| st.budget).unwrap_or_default();
        let (line, over) = points_line(d.points, d.level, budget);
        let points = if over {
            inline_error(cx, line).text_sm().into_any_element()
        } else {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(line)
                .into_any_element()
        };
        let mut grid = v_flex().gap_3();
        for row in STAT_ROWS {
            let mut r = h_flex().items_start().gap_6();
            for &i in row {
                r = r.child(self.stat_cell(i, d, cx));
            }
            grid = grid.child(r);
        }
        let can_reset = !d.read_only && d.baseline.is_some_and(|b| b != d.stats);
        section(cx, "Stats")
            .aside(points)
            .child(grid)
            .footer(
                h_flex()
                    .gap_4()
                    .child(div().flex_1().min_w_0().child(
                        "Gains on top of class and personal bases; the slider maximum is the level.",
                    ))
                    .child(
                        Button::new("stats-reset")
                            .small()
                            .outline()
                            .label("Reset to loaded")
                            .tooltip("Put the 9 stats back to the last loaded or saved values")
                            .disabled(!can_reset)
                            .on_click(cx.listener(|this, _, _, cx| this.act(m::reset_stats, cx))),
                    ),
            )
            .into_any_element()
    }

    fn detail(&mut self, d: &UnitDetail, cx: &mut Context<Self>) -> AnyElement {
        let mut body = content(Width::Wide);
        if d.duplicate {
            body = body.child(inline_warning(cx, DUPLICATE).text_sm());
        } else if d.read_only {
            body = body.child(inline_warning(cx, READ_ONLY).text_sm());
        }
        if let Some(n) = &self.notice {
            body = body.child(inline_error(cx, n.clone()).text_sm());
        }
        let facts = format!(
            "Max HP {} \u{b7} growth seed {}",
            d.max_hp,
            match d.growth_seed {
                Some(s) => format!("{s:08x} (read-only)"),
                None => "none (read-only)".to_string(),
            }
        );
        let level = section(cx, "Level")
            .aside(help_text(cx, facts).text_sm())
            .child(self.level_row(d, cx));
        let tab_ix = match self.tab {
            Tab::Items => 0,
            Tab::Classes => 1,
            Tab::Skills => 2,
        };
        let tabs = TabBar::new("unit-tabs")
            .underline()
            .selected_index(tab_ix)
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.tab = match ix {
                    0 => Tab::Items,
                    1 => Tab::Classes,
                    _ => Tab::Skills,
                };
                cx.notify();
            }))
            .child(TabItem::new().label("Items"))
            .child(TabItem::new().label("Classes"))
            .child(TabItem::new().label("Skills"));
        let tab_body = match self.tab {
            Tab::Items => self.items_tab(d, cx),
            Tab::Classes => self.classes_tab(d, cx),
            Tab::Skills => self.skills_tab(d, cx),
        };
        body = body
            .child(level)
            .child(self.stats_section(d, cx))
            .child(v_flex().gap_3().child(tabs).child(tab_body));

        let mut status = h_flex().gap_2();
        if d.name.inferred {
            status = status.child(inferred_badge());
        }
        if d.read_only {
            status = status.child(tag("read-only"));
        }
        page(cx)
            .child(page_header(
                cx,
                shown(&d.name),
                Some(format!("{} \u{b7} Lv {} \u{b7} {:08x}", shown(&d.class), d.level, d.person).into()),
                status,
            ))
            .child(scroll_area("unit-detail").child(body))
            .into_any_element()
    }
}

impl Render for UnitsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(rows) = self.with_state(cx, |st| unit_rows(st, st.slot)) else {
            return page(cx)
                .child(empty_state(cx, IconName::FolderOpen, "No save open", "Open a save folder to edit units."))
                .into_any_element();
        };
        let selected = self.target.map(|t| t.1);
        let detail = self
            .target
            .and_then(|(s, p)| self.with_state(cx, |st| unit_detail(st, s, p)).flatten());
        let list_pane = v_flex()
            .flex_none()
            .w(LIST_WIDTH)
            .h_full()
            .border_r_1()
            .border_color(cx.theme().border)
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.modifiers.shift || k.modifiers.control || k.modifiers.alt {
                    return;
                }
                let delta = match k.key.as_str() {
                    "down" => 1,
                    "up" => -1,
                    _ => return,
                };
                cx.stop_propagation();
                this.step_selection(delta, window, cx);
            }))
            .child(
                div()
                    .flex_none()
                    .p_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Input::new(&self.search)
                            .prefix(Icon::new(IconName::Search).size_4().text_color(cx.theme().muted_foreground))
                            .cleanable(true),
                    ),
            )
            .child(self.list(rows, selected, cx));
        let right = match detail {
            Some(d) => self.detail(&d, cx),
            None => page(cx)
                .child(empty_state(
                    cx,
                    IconName::User,
                    "No unit selected",
                    "Pick a unit in the list to edit its level, stats, items, class and skills.",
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
