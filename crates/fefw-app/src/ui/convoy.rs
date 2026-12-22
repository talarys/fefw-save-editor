//! The Convoy page: a searchable, scrolling list of the non-empty slots and the edit controls.
use std::rc::Rc;

use fefw_data::Category;
use gpui::{
    App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px, uniform_list,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{ActiveTheme, Disableable, WindowExt};

use super::picker::{OnPick, PickerView};
use super::shell::{AppModel, Page};
use super::widgets::{inferred_badge, inline_error};
use crate::model::convoy::{
    self as m, ConvoyRow, DAMAGED_TEXT, Health, STACK_MAX, add, apply_convoy,
    remove, set_qty, view,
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
            notice: None,
            away: true,
            _subs: subs,
        }
    }

    fn data(&self, cx: &App) -> Option<(usize, m::Health, Vec<ConvoyRow>, usize)> {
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

    fn open_materials(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value("5"));
        let err: Entity<Option<String>> = cx.new(|_| None);
        window.open_dialog(cx, move |dialog, _, cx| {
            let (input, err2, model) = (input.clone(), err.clone(), model.clone());
            let mut col = div()
                .flex()
                .flex_col()
                .gap_2()
                .child("Set every material to this quantity (added when absent).")
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .text_xs()
                        .child(inferred_badge())
                        .child("Which items count as materials and where they go is inferred from saves."),
                )
                .child(div().w(px(120.0)).child(Input::new(&input)));
            if let Some(e) = err.read(cx) {
                col = col.child(inline_error(cx, e.clone()));
            }
            dialog.title("All materials").child(col).footer(
                Button::new("mat-go").label("Apply").primary().on_click(
                    move |_, window, cx| {
                        let text = input.read(cx).value().to_string();
                        let r = parse_qty(&text).and_then(|q| {
                            if q == 0 {
                                return Err("Quantity must be at least 1".to_string());
                            }
                            model.update(cx, |model, cx| {
                                let r = match model.state.as_mut() {
                                    Some(st) => {
                                        let slot = st.slot;
                                        let names = st.names.clone();
                                        let mut rep = None;
                                        let r = apply_convoy(st, slot, |c| {
                                            let ids = m::group_items(&names, m::GroupKey::Materials);
                                            let (d, r) = m::give_all(c, &names, &ids, q)?;
                                            rep = Some(r);
                                            Ok(d)
                                        });
                                        if let (Ok(()), Some(r)) = (&r, rep) {
                                            st.status = format!(
                                                "Materials: {} set, {} added, {} refused (home-slot and materials rules are inferred)",
                                                r.set, r.added_stacks, r.refused()
                                            );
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
                            Err(e) => err2.update(cx, |v, cx| {
                                *v = Some(e);
                                cx.notify();
                            }),
                        }
                    },
                ),
            )
        });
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
        let shown_rows: Vec<ConvoyRow> = rows
            .into_iter()
            .filter(|r| {
                q.words.iter().all(|w| {
                    r.search_text.to_lowercase().contains(w.as_str())
                        || format!("{:08x}", r.id).contains(w.trim_start_matches("0x"))
                })
            })
            .collect();
        let selected = self.selected.map(|s| s.0);
        let this = cx.entity();
        let list = uniform_list("convoy-rows", shown_rows.len(), {
            let rows = shown_rows.clone();
            move |range, _, cx| {
                range
                    .map(|i| {
                        let r = rows[i].clone();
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
                            .px_2()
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
            .child(
                Button::new("cv-mat")
                    .label("All materials\u{2026}")
                    .disabled(!can_add)
                    .on_click(cx.listener(|this, _, window, cx| this.open_materials(window, cx))),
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
                    "Without name tables, adding items and All materials are off; quantities of existing slots can still change.",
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
