//! The Convoy page: a searchable, scrolling list of the non-empty slots and the edit controls.
use std::rc::Rc;

use fefw_data::Category;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable, StyledExt, WindowExt, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Subscription, Window, div, rems,
};
use std::collections::HashSet;

use super::picker::{OnPick, PickerView};
use super::shell::{AppModel, Page};
use super::widgets::{
    VALUE_WIDTH, Width, content, empty_state, help_text, inferred_badge, inline_error,
    inline_warning, page, page_header, scroll_area, selectable_row, tag, wheel_number,
};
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
        if self.selected == Some((index, id)) {
            return; // a click inside the selected row keeps the typing
        }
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
            let sub = cx.subscribe_in(&input, window, |this: &mut GroupDialog, _, e: &InputEvent, window, cx| {
                match e {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.apply(window, cx),
                    _ => {}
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
        let title = if all {
            format!("Set quantity of all: {label}")
        } else {
            format!("Set quantity: {label}")
        };
        let focus = view.read(cx).input.clone();
        focus.update(cx, |i, cx| i.focus(window, cx));
        window.open_dialog(cx, move |dialog, window, cx| {
            let ok = view.read(cx).preview(cx).is_ok();
            let v2 = view.clone();
            dialog
                .w(rems(30.0).to_pixels(window.rem_size()))
                .title(div().font_semibold().child(title.clone()))
                .child(view.clone())
                .footer(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .child(
                            Button::new("grp-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("grp-apply")
                                .label("Apply")
                                .primary()
                                .disabled(!ok)
                                .on_click(move |_, window, cx| {
                                    v2.update(cx, |v, cx| v.apply(window, cx))
                                }),
                        ),
                )
        });
    }

    fn toggle(&mut self, key: GroupKey, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }

    /// Ctrl+F on this page.
    pub fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.focus(window, cx));
    }

    fn remove_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((index, _)) = self.selected {
            let _ = self.run(move |st, slot| apply_convoy(st, slot, |c| remove(c, index)), cx);
            self.sync(window, cx);
        }
    }

    /// One group: a header (fold toggle, name, count, group commands) and its rows.
    fn group(
        &self,
        head: Head,
        rows: Vec<m::ConvoyRow>,
        st: &Ui,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (key, label, count, open) = head;
        let gid = group_id(key);
        let muted = cx.theme().muted_foreground;
        let searching = st.searching;
        let toggle = h_flex()
            .id(("cv-group", gid))
            .flex_1()
            .min_w_0()
            .gap_2()
            .py_1()
            .when(!searching, |d| d.cursor_pointer())
            .child(
                Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight })
                    .size_4()
                    .text_color(muted),
            )
            .child(div().text_sm().font_semibold().truncate().child(label))
            .child(tag(count.to_string()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !searching {
                    this.toggle(key, cx)
                }
            }));
        let header = h_flex()
            .gap_2()
            .px_3()
            .py_1p5()
            .child(toggle)
            .child(
                Button::new(("cg-set", gid))
                    .small()
                    .ghost()
                    .label("Set quantity\u{2026}")
                    .tooltip("Set every stack of this type already in the convoy")
                    .disabled(!st.can_add)
                    .on_click(cx.listener(move |this, _, window, cx| this.open_group(key, false, window, cx))),
            )
            .child(
                Button::new(("cg-all", gid))
                    .small()
                    .outline()
                    .label("Set quantity of all\u{2026}")
                    .tooltip("Bring every item of this type to N")
                    .disabled(!st.can_add)
                    .on_click(cx.listener(move |this, _, window, cx| this.open_group(key, true, window, cx))),
            );
        let mut body = v_flex().border_t_1().border_color(cx.theme().border).p_1();
        if rows.is_empty() {
            body = body.child(div().px_3().py_2().child(help_text(cx, "No items of this type.")));
        }
        for r in rows {
            body = body.child(self.row(r, st, cx));
        }
        Collapsible::new()
            .open(open)
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(header)
            .content(body)
            .into_any_element()
    }

    /// One convoy slot on fixed columns; the selected row holds the quantity editor.
    fn row(&self, r: m::ConvoyRow, st: &Ui, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let (index, id) = (r.index, r.id);
        let selected = self.selected.map(|s| s.0) == Some(index);
        let kind = match r.own_slot {
            Some(true) => "per copy",
            Some(false) => "stack",
            None => "",
        };
        let qty: AnyElement = if selected {
            let view = cx.entity().downgrade();
            wheel_number(&self.qty, 0..=i64::from(STACK_MAX), st.editable, move |window, cx| {
                let _ = view.update(cx, |v, cx| v.commit_qty(false, window, cx));
            })
            .w(VALUE_WIDTH)
            .into_any_element()
        } else {
            div()
                .w(VALUE_WIDTH)
                .pr_3()
                .text_right()
                .font_family("monospace")
                .child(r.qty.to_string())
                .into_any_element()
        };
        let actions = h_flex().flex_none().w(ACTIONS_WIDTH).gap_1().justify_end().when(selected, |a| {
            a.child(
                Button::new("cv-set")
                    .small()
                    .outline()
                    .label("Set")
                    .disabled(!st.editable)
                    .on_click(cx.listener(|this, _, window, cx| this.commit_qty(true, window, cx))),
            )
            .child(
                Button::new("cv-rm")
                    .small()
                    .ghost()
                    .icon(IconName::Delete)
                    .tooltip("Remove from the convoy")
                    .disabled(!st.editable)
                    .on_click(cx.listener(|this, _, window, cx| this.remove_selected(window, cx))),
            )
        });
        selectable_row(cx, ("crow", index), selected)
            .min_h_8()
            .child(
                div()
                    .flex_none()
                    .w(rems(2.0))
                    .text_right()
                    .text_xs()
                    .text_color(muted)
                    .child((index + 1).to_string()),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().min_w_0().truncate().child(shown(&r.name)))
                    .children(r.name.inferred.then(inferred_badge)),
            )
            .child(
                div()
                    .flex_none()
                    .w(rems(4.5))
                    .children((r.forge > 0).then(|| tag(format!("forge +{}", r.forge)))),
            )
            .child(
                h_flex()
                    .flex_none()
                    .w(rems(8.0))
                    .gap_1()
                    .text_xs()
                    .text_color(muted)
                    .child(kind)
                    .children((r.inferred && r.own_slot.is_some()).then(inferred_badge)),
            )
            .child(div().flex_none().child(qty))
            .child(actions)
            .on_click(cx.listener(move |this, _, window, cx| this.select(index, id, window, cx)))
            .into_any_element()
    }
}

/// A group header: key, label, item count, open.
type Head = (GroupKey, String, usize, bool);

/// Width of the row's command column (Set and Remove on the selected row).
const ACTIONS_WIDTH: gpui_kit::Rems = gpui_kit::Rems(5.5);

/// Page-wide facts the rows and headers need.
struct Ui {
    editable: bool,
    can_add: bool,
    searching: bool,
}

/// A stable element id per group.
fn group_id(key: GroupKey) -> usize {
    match key {
        GroupKey::Kind(k) => usize::from(k),
        GroupKey::Materials => 1000,
        GroupKey::Unknown => 1001,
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
        let view = cx.entity().downgrade();
        let mut col = v_flex()
            .gap_3()
            .text_sm()
            .child(text)
            .when(self.all, |c| {
                c.child(
                    h_flex()
                        .gap_2()
                        .child(inferred_badge())
                        .child(help_text(cx, "Where items go is inferred from saves.")),
                )
            })
            .child(
                h_flex().gap_3().child("Quantity").child(
                    wheel_number(&self.input, 0..=i64::from(STACK_MAX), true, move |_, cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    })
                    .w(VALUE_WIDTH),
                ),
            );
        match self.preview(cx) {
            Ok(lines) => {
                for (l, warn) in lines {
                    col = col.child(if warn {
                        inline_warning(cx, l).into_any_element()
                    } else {
                        help_text(cx, l).into_any_element()
                    });
                }
            }
            Err(e) => col = col.child(inline_error(cx, e)),
        }
        if let Some(e) = &self.error {
            col = col.child(inline_error(cx, e.clone()));
        }
        col
    }
}

impl Render for ConvoyView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((_, health, rows, free)) = self.data(cx) else {
            return page(cx)
                .child(empty_state(cx, IconName::FolderOpen, "No save open", "Open a save folder to edit the convoy."))
                .into_any_element();
        };
        let ids_only = self
            .model
            .read(cx)
            .state
            .as_ref()
            .is_some_and(|s| s.names.tables.is_none());
        let editable = matches!(health, Health::Ok | Health::Unknown(_));
        let q = Query::parse(&self.search.read(cx).value());
        let ui = Ui {
            editable,
            can_add: editable && !ids_only,
            searching: !q.words.is_empty(),
        };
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
        let total = rows.len();
        let actions = h_flex()
            .gap_2()
            .child(
                div().w(rems(16.0)).child(
                    Input::new(&self.search)
                        .small()
                        .prefix(Icon::new(IconName::Search).size_4().text_color(cx.theme().muted_foreground))
                        .cleanable(true),
                ),
            )
            .child(
                Button::new("cv-add")
                    .small()
                    .primary()
                    .icon(IconName::Plus)
                    .label("Add item\u{2026}")
                    .disabled(!ui.can_add)
                    .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx))),
            );
        let header = page_header(
            cx,
            "Convoy",
            Some(format!("{total} items \u{b7} {free} free slots").into()),
            actions,
        );

        let mut body = content(Width::Wide).gap_3();
        match &health {
            Health::Damaged(_) => body = body.child(inline_warning(cx, DAMAGED_TEXT).text_sm()),
            Health::Missing => {
                return page(cx)
                    .child(header)
                    .child(empty_state(cx, IconName::Inbox, "No convoy", "This save has no convoy."))
                    .into_any_element();
            }
            Health::Ok | Health::Unknown(_) => {}
        }
        if ids_only {
            body = body.child(
                inline_warning(
                    cx,
                    "Without name tables, adding items and the group commands are off; quantities of existing slots can still change.",
                )
                .text_sm(),
            );
        }
        if let Some(e) = self.qty_error.as_ref().or(self.notice.as_ref()) {
            body = body.child(inline_error(cx, e.clone()).text_sm());
        }

        let shown_lines = lines(&groups, &rows, &q, &self.collapsed);
        if shown_lines.is_empty() {
            body = body.child(empty_state(
                cx,
                IconName::Search,
                "No items match",
                "Change or clear the search to see the convoy.",
            ));
        }
        let mut current: Option<(Head, Vec<m::ConvoyRow>)> = None;
        let mut cards = Vec::new();
        for line in shown_lines {
            match line {
                Line::Header { key, label, count, open } => {
                    if let Some((h, r)) = current.take() {
                        cards.push(self.group(h, r, &ui, cx));
                    }
                    current = Some(((key, label, count, open), Vec::new()));
                }
                Line::Row(r) => {
                    if let Some((_, v)) = current.as_mut() {
                        v.push(r);
                    }
                }
            }
        }
        if let Some((h, r)) = current.take() {
            cards.push(self.group(h, r, &ui, cx));
        }
        body = body.child(v_flex().gap_2().children(cards));

        page(cx)
            .child(header)
            .child(scroll_area("convoy").child(body))
            .into_any_element()
    }
}
