//! The Convoy page: a searchable, scrolling list of the non-empty slots and the edit controls.
use std::rc::Rc;

use fefw_data::Category;
use gpui_kit::{
    App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px, uniform_list,
};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, WindowExt};
use std::collections::HashSet;

use super::picker::{OnPick, PickerView};
use super::shell::{AppModel, Page};
use super::widgets::{inferred_badge, inline_error};
use crate::model::convoy::{
    self as m, DAMAGED_TEXT, GroupKey, Health, Line, STACK_MAX, add, all_groups, apply_convoy,
    give_all, group_items, group_label, lines, remove, set_group_qty, set_qty, view,
};
use crate::model::search::{Picker, Query, shown};
use crate::model::state::AppState;

fn parse_qty(text: &str) -> Result<u16, String> {
    text.trim()
        .parse::<u16>()
        .ok()
        .filter(|q| *q <= STACK_MAX)
        .ok_or_else(|| format!("Quantity must be a whole number from 0 to {STACK_MAX}"))
}

pub struct ConvoyView {
    model: Entity<AppModel>,
    search: Entity<InputState>,
    qty: Entity<InputState>,
    qty_synced: String,
    qty_error: Option<String>,
    /// Selected slot index and the item it held when selected.
    selected: Option<(usize, u32)>,
    slot: Option<usize>,
    /// Groups folded shut (session only); every group starts folded.
    collapsed: HashSet<GroupKey>,
    collapsed_init: bool,
    notice: Option<String>,
    away: bool,
    _subs: Vec<Subscription>,
}

impl ConvoyView {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search the convoy"));
        let qty = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe_in(&search, window, |_, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&qty, window, |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.commit_qty(false, window, cx);
                }
            }),
            cx.observe_in(&model, window, |this, _, window, cx| this.sync(window, cx)),
        ];
        ConvoyView {
            model,
            search,
            qty,
            qty_synced: String::new(),
            qty_error: None,
            selected: None,
            slot: None,
            collapsed: HashSet::new(),
            collapsed_init: false,
            notice: None,
            away: true,
            _subs: subs,
        }
    }

    fn data(&self, cx: &App) -> Option<(usize, m::Health, Vec<m::ConvoyRow>, usize)> {
        self.model.read(cx).state.as_ref().map(|st| {
            let (h, rows, free) = view(&st.session, st.slot, &st.names);
            (st.slot, h, rows, free)
        })
    }

    /// Keeps the selection valid and the quantity field in step with the state; typing in
    /// progress is only dropped when the slot, page or selection changes.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.read(cx).page != Page::Convoy {
            self.away = true;
            return;
        }
        let Some((slot, _, rows, _)) = self.data(cx) else {
            return;
        };
        let mut force = std::mem::take(&mut self.away);
        if self.slot != Some(slot) {
            self.slot = Some(slot);
            self.selected = None;
            self.notice = None;
            force = true;
        }
        if let Some((i, id)) = self.selected
            && !rows.iter().any(|r| r.index == i && r.id == id)
        {
            self.selected = None;
            force = true;
        }
        let want = self
            .selected
            .and_then(|(i, _)| rows.iter().find(|r| r.index == i))
            .map(|r| r.qty.to_string())
            .unwrap_or_default();
        if force || want != self.qty_synced {
            self.qty
                .update(cx, |i, cx| i.set_value(want.clone(), window, cx));
            self.qty_synced = want;
            self.qty_error = None;
        }
        cx.notify();
    }

    fn select(&mut self, index: usize, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some((index, id));
        self.qty_synced = "\u{0}".into(); // force a rewrite
        self.sync(window, cx);
    }

    fn run(
        &mut self,
        f: impl FnOnce(&mut AppState, usize) -> Result<(), String>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(slot) = self.slot else {
            return Err("No save is open".into());
        };
        let r = self.model.update(cx, |model, cx| {
            let r = match model.state.as_mut() {
                Some(st) => f(st, slot),
                None => Err("No save is open".to_string()),
            };
            cx.notify();
            r
        });
        self.notice = r.clone().err();
        cx.notify();
        r
    }

    fn commit_qty(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, id)) = self.selected else {
            return;
        };
        let text = self.qty.read(cx).value().to_string();
        if !force && text == self.qty_synced {
            return;
        }
        let r = parse_qty(&text).and_then(|q| {
            self.run(
                move |st, slot| {
                    let names = st.names.clone();
                    apply_convoy(st, slot, move |c| {
                        let same = c
                            .slots
                            .get(index)
                            .and_then(|s| s.item.as_ref())
                            .is_some_and(|i| i.id == id);
                        if !same {
                            return Err("That slot changed; select it again".into());
                        }
                        set_qty(c, &names, index, q)
                    })
                },
                cx,
            )
        });
        self.qty_error = r.err();
        self.notice = None;
        self.qty_synced = "\u{0}".into();
        self.sync(window, cx);
    }

    fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        let m2 = model.clone();
        let on_pick: OnPick = Rc::new(move |id, q, _w, cx| {
            let q = parse_qty(q).and_then(|q| {
                if q == 0 {
                    Err("Quantity must be at least 1".to_string())
                } else {
                    Ok(q)
                }
            })?;
            m2.update(cx, |model, cx| {
                let r = match model.state.as_mut() {
                    Some(st) => {
                        let slot = st.slot;
                        let names = st.names.clone();
                        let r = apply_convoy(st, slot, move |c| add(c, &names, id, q));
                        if r.is_ok() {
                            st.status =
                                "Added to the convoy (home-slot rule is inferred)".to_string();
                        }
                        r
                    }
                    None => Err("No save is open".to_string()),
                };
                cx.notify();
                r
            })
        });
        PickerView::open(
            window,
            cx,
            model,
            "Add item to the convoy",
            Picker {
                cat: Category::Item,
                kind: None,
                any_type: true,
            },
            Some("1"),
            on_pick,
        );
    }

    fn open_group(&mut self, key: GroupKey, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        let label = group_label(key);
        let view = cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value("1"));
            let sub = cx.subscribe_in(&input, window, |_, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            });
            GroupDialog {
                model,
                key,
                all,
                input,
                error: None,
                _sub: sub,
            }
        });
        let title = format!("Set quantity: {label}");
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title(title.clone()).child(view.clone())
        });
    }

    fn toggle(&mut self, key: GroupKey, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }
}

/// The body of the two group dialogs ("Set quantity" for stacks present, "Set quantity of all").
struct GroupDialog {
    model: Entity<AppModel>,
    key: GroupKey,
    all: bool,
    input: Entity<InputState>,
    error: Option<String>,
    _sub: Subscription,
}

impl GroupDialog {
    /// Dry run on the current convoy: the preview lines, or the reason the input is refused.
    fn preview(&self, cx: &App) -> Result<Vec<(String, bool)>, String> {
        let q = parse_qty(&self.input.read(cx).value())?;
        let st = self.model.read(cx).state.as_ref().ok_or("No save is open")?;
        let c = m::read_convoy(st, st.slot).ok_or("This save has no convoy")?;
        if self.all {
            let ids = group_items(&st.names, self.key);
            let (_, r) = give_all(&c, &st.names, &ids, q)?;
            let mut v = vec![(
                format!(
                    "Sets {}, adds {} stacks and {} copies. Copies need {} free slots; {} are free.",
                    r.set, r.added_stacks, r.added_copies, r.copies_needed, r.pool_free
                ),
                false,
            )];
            if r.refused() > 0 {
                v.push((
                    format!(
                        "{} item(s) would be refused: {} no free slot, {} slot unknown, {} slot taken.",
                        r.refused(),
                        r.no_room,
                        r.no_home,
                        r.blocked
                    ),
                    true,
                ));
            }
            Ok(v)
        } else {
            let (_, r) = set_group_qty(&c, &st.names, self.key, q)?;
            Ok(vec![(
                format!("Sets {}, skips {} (per-copy or forged).", r.set, r.skipped),
                false,
            )])
        }
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.key;
        let all = self.all;
        let label = group_label(key);
        let r = parse_qty(&self.input.read(cx).value()).and_then(|q| {
            self.model.update(cx, |model, cx| {
                let r = match model.state.as_mut() {
                    Some(st) => {
                        let slot = st.slot;
                        let names = st.names.clone();
                        let ids = group_items(&names, key);
                        let mut status = String::new();
                        let r = apply_convoy(st, slot, |c| {
                            if all {
                                let (d, r) = give_all(c, &names, &ids, q)?;
                                status = format!(
                                    "{label}: {} items set to {q} ({} stacks set, {} stacks and {} copies added), {} refused (home-slot rule is inferred)",
                                    ids.len().saturating_sub(r.refused()),
                                    r.set,
                                    r.added_stacks,
                                    r.added_copies,
                                    r.refused()
                                );
                                Ok(d)
                            } else {
                                let (d, r) = set_group_qty(c, &names, key, q)?;
                                status = format!(
                                    "{label}: {} set, {} skipped (per-copy or forged)",
                                    r.set, r.skipped
                                );
                                Ok(d)
                            }
                        });
                        if r.is_ok() {
                            st.status = status;
                        }
                        r
                    }
                    None => Err("No save is open".to_string()),
                };
                cx.notify();
                r
            })
        });
        match r {
            Ok(()) => window.close_dialog(cx),
            Err(e) => {
                self.error = Some(e);
                cx.notify();
            }
        }
    }
}

impl Render for GroupDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = if self.all {
            "Set quantity of each to N. Stacks are set to N (added when absent); per-copy items are topped up to N copies, never beyond, never removed."
        } else {
            "Sets every stacking item of this type already in the convoy. Per-copy items and forged copies are skipped."
        };
        let mut col = div().flex().flex_col().gap_2().child(text);
        if self.all {
            col = col.child(
                div()
                    .flex()
                    .gap_1()
                    .text_xs()
                    .child(inferred_badge())
                    .child("Where items go is inferred from saves."),
            );
        }
        col = col.child(div().w(px(120.0)).child(Input::new(&self.input)));
        let mut ok = true;
        match self.preview(cx) {
            Ok(lines) => {
                for (l, warn) in lines {
                    let c = if warn {
                        cx.theme().warning
                    } else {
                        cx.theme().muted_foreground
                    };
                    col = col.child(div().text_sm().text_color(c).child(l));
                }
            }
            Err(e) => {
                ok = false;
                col = col.child(inline_error(cx, e));
            }
        }
        if let Some(e) = &self.error {
            col = col.child(inline_error(cx, e.clone()));
        }
        col.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(Button::new("grp-cancel").label("Cancel").on_click(|_, window, cx| {
                    window.close_dialog(cx)
                }))
                .child(
                    Button::new("grp-apply")
                        .label("Apply")
                        .primary()
                        .disabled(!ok)
                        .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                ),
        )
    }
}

impl Render for ConvoyView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let Some((_, health, rows, free)) = self.data(cx) else {
            return div().p_4().child("No save is open").into_any_element();
        };
        let ids_only = self
            .model
            .read(cx)
            .state
            .as_ref()
            .is_some_and(|s| s.names.tables.is_none());
        let editable = matches!(health, Health::Ok | Health::Unknown(_));
        let can_add = editable && !ids_only;
        let q = Query::parse(&self.search.read(cx).value());
        let groups = self
            .model
            .read(cx)
            .state
            .as_ref()
            .map(|st| all_groups(&st.names))
            .unwrap_or_default();
        if !self.collapsed_init {
            self.collapsed_init = true;
            self.collapsed = groups.iter().copied().chain(rows.iter().map(|r| r.group)).collect();
        }
        let searching = !q.words.is_empty();
        let shown_lines = lines(&groups, &rows, &q, &self.collapsed);
        let selected = self.selected.map(|s| s.0);
        let this = cx.entity();
        let list = uniform_list("convoy-rows", shown_lines.len(), {
            let lines = shown_lines;
            move |range, _, cx| {
                range
                    .map(|i| match lines[i].clone() {
                        Line::Header { key, label, count, open } => {
                            let (t1, t2, t3) = (this.clone(), this.clone(), this.clone());
                            let arrow = if open { "\u{25be}" } else { "\u{25b8}" };
                            div()
                                .id(("chead", i))
                                .h(px(28.0))
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .bg(cx.theme().secondary)
                                .on_click(move |_, _, cx| {
                                    if !searching {
                                        t1.update(cx, |v, cx| v.toggle(key, cx))
                                    }
                                })
                                .child(format!("{arrow} {label} ({count})"))
                                .child(div().flex_1())
                                .child(
                                    Button::new(("cg-set", i))
                                        .label("Set qty\u{2026}")
                                        .disabled(!can_add)
                                        .on_click(move |_, window, cx| {
                                            t2.update(cx, |v, cx| v.open_group(key, false, window, cx))
                                        }),
                                )
                                .child(
                                    Button::new(("cg-all", i))
                                        .label("Set quantity of all\u{2026}")
                                        .disabled(!can_add)
                                        .on_click(move |_, window, cx| {
                                            t3.update(cx, |v, cx| v.open_group(key, true, window, cx))
                                        }),
                                )
                        }
                        Line::Row(r) => {
                            let (index, id) = (r.index, r.id);
                            let this = this.clone();
                            let kind = match r.own_slot {
                                Some(true) => "per copy",
                                Some(false) => "stack",
                                None => "",
                            };
                            let mut row = div()
                                .id(("crow", index))
                                .h(px(28.0))
                                .flex()
                                .items_center()
                                .gap_3()
                                .pl_6()
                                .pr_2()
                                .on_click(move |_, window, cx| {
                                    this.update(cx, |v, cx| v.select(index, id, window, cx))
                                })
                                .child(div().w(px(40.0)).child((r.index + 1).to_string()))
                                .child(div().w(px(340.0)).child(shown(&r.name)))
                                .child(div().w(px(50.0)).child(r.qty.to_string()))
                                .child(div().w(px(70.0)).text_color(cx.theme().muted_foreground).child(
                                    if r.forge > 0 {
                                        format!("forge +{}", r.forge)
                                    } else {
                                        String::new()
                                    },
                                ))
                                .child(div().text_color(cx.theme().muted_foreground).child(kind));
                            if r.inferred && r.own_slot.is_some() {
                                row = row.child(inferred_badge());
                            }
                            if selected == Some(index) {
                                row = row.bg(cx.theme().accent);
                            }
                            row
                        }
                    })
                    .collect()
            }
        })
        .flex_1()
        .min_h_0();

        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(border)
            .child(div().w(px(260.0)).child(Input::new(&self.search)))
            .child(
                Button::new("cv-add")
                    .label("Add item")
                    .disabled(!can_add)
                    .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx))),
            )
            .child(div().text_sm().text_color(muted).child(format!("{free} free slots")));
        let sel = self.selected;
        bar = bar
            .child(div().flex_1())
            .child(div().text_sm().child("Quantity"))
            .child(div().w(px(90.0)).child(Input::new(&self.qty)))
            .child(
                Button::new("cv-set")
                    .label("Set")
                    .disabled(!editable || sel.is_none())
                    .on_click(cx.listener(|this, _, window, cx| this.commit_qty(true, window, cx))),
            )
            .child(
                Button::new("cv-rm")
                    .label("Remove")
                    .disabled(!editable || sel.is_none())
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some((index, _)) = this.selected {
                            let _ = this.run(
                                move |st, slot| {
                                    apply_convoy(st, slot, |c| remove(c, index))
                                },
                                cx,
                            );
                            this.sync(window, cx);
                        }
                    })),
            );

        let mut col = div().size_full().flex().flex_col().child(bar);
        let mut notes = div().flex().flex_col().px_3().gap_1();
        match &health {
            Health::Damaged(_) => {
                notes = notes.child(div().text_color(cx.theme().warning).child(DAMAGED_TEXT))
            }
            Health::Missing => notes = notes.child("This save has no convoy."),
            Health::Ok | Health::Unknown(_) => {}
        }
        if ids_only {
            notes = notes.child(
                div().text_color(muted).child(
                    "Without name tables, adding items and the group buttons are off; quantities of existing slots can still change.",
                ),
            );
        }
        if let Some(e) = self.qty_error.as_ref().or(self.notice.as_ref()) {
            notes = notes.child(inline_error(cx, e.clone()));
        }
        col = col.child(notes).child(list);
        col.into_any_element()
    }
}
