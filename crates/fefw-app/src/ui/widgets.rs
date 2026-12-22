//! Shared building blocks for every page. Use these instead of styling pages by hand, so
//! all pages share one spine, one spacing scale and one set of states.
//!
//! How a page is put together (Settings and Units are the reference pages):
//!
//! ```text
//! page()                                  full-size column on the window background
//! ├─ page_header(title, subtitle, actions)  title on the left, page actions on the right
//! └─ scroll_area(id)                         owns the scrollbar at the window edge
//!    └─ content(Width::Form | Width::Wide)   left-aligned column with a max width
//!       ├─ section(title)                     GroupBox card; .child(..) its rows
//!       │  ├─ form_row(label, control)        label column + control column
//!       │  │    .help(text) / .error(text) / .warning(text)  message under the control
//!       │  └─ readout(label, value)           read-only value in the same columns
//!       └─ empty_state(icon, title, text)     when there is nothing to show
//! ```
//!
//! Number boxes go through `wheel_number(input, range, enabled, commit)`: the mouse wheel
//! over the focused box (click into it first; an unfocused box lets the page scroll) steps the value by 1 (up = more), clamped to `range`, and calls the same
//! commit as Enter once the wheel has been still for `WHEEL_SETTLE`, so a burst of ticks is
//! one validated edit and one undo step. Every scrolling area shows the kit's scrollbar:
//! `scroll_area` for pages and panes, `list_scrollbar` around a `uniform_list`.
//!
//! Rules the helpers encode (keep them when adding pages):
//! - Colours come from `cx.theme()` only; spacing and sizes use the rem helpers
//!   (`gap_2`, `w_20`, `rems(..)`), never `px(..)`.
//! - Content is left-aligned on the header's leading edge and capped at a max width, so
//!   nothing stretches across a wide window. Lists in master-detail pages are a fixed
//!   `LIST_WIDTH` column; the detail pane uses `content(Width::Wide)`.
//! - Numbers sit in fixed-width boxes (`VALUE_WIDTH`) so columns line up row to row.
//! - Status is never colour alone: errors and warnings carry an icon and words.
//! - Selection uses the row's own fill (`selectable_row`), never a side bar.
//! - Buttons that open a dialog end with `…`; primary only for the page's default commit.
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::{Scrollable, ScrollableElement, ScrollbarMode};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable, StyledExt, Theme, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, EntityId, Focusable, InteractiveElement, ScrollEvent,
    UniformListScrollHandle, IntoElement, ParentElement, Rems,
    RenderOnce, SharedString, Stateful, Styled, Window, div, rems,
};

/// Width of the label column in form rows.
pub const LABEL_WIDTH: Rems = Rems(9.0);
/// Width of a number box (level, stats, quantities).
pub const VALUE_WIDTH: Rems = Rems(4.5);
/// Width of the collection column in master-detail pages.
pub const LIST_WIDTH: Rems = Rems(15.0);

/// How wide a page's content column may grow.
#[derive(Clone, Copy)]
pub enum Width {
    /// Settings-like pages: one column of labelled fields.
    Form,
    /// Detail panes and tables: more room, still bounded.
    Wide,
}

impl Width {
    fn max(self) -> Rems {
        match self {
            Width::Form => rems(42.0),
            Width::Wide => rems(52.0),
        }
    }
}

/// The page surface: fills the area right of the sidebar.
pub fn page(cx: &App) -> Div {
    v_flex()
        .size_full()
        .min_w_0()
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
}

/// Page title row: title (and optional muted subtitle) on the leading edge, actions on the
/// trailing edge. Shares the `px_6` inset with `content`, so titles and sections line up.
pub fn page_header(
    cx: &App,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    actions: impl IntoElement,
) -> Div {
    h_flex()
        .flex_none()
        .gap_4()
        .px_6()
        .py_3()
        .min_h(rems(3.5))
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_lg().font_semibold().child(title.into()))
                .children(subtitle.map(|s| {
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(s)
                })),
        )
        .child(h_flex().flex_none().gap_2().child(actions))
}

/// The scroll owner of a page or pane, with the kit's vertical scrollbar at its edge; put
/// `content` inside it.
pub fn scroll_area(id: impl Into<ElementId>) -> Scrollable<Div> {
    let id = id.into();
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scrollbar()
        .id(id)
}

/// Wraps a `uniform_list` (tracked by `handle`) so it fills the pane and shows the kit's
/// vertical scrollbar.
pub fn list_scrollbar(handle: &UniformListScrollHandle, list: impl IntoElement) -> Div {
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .child(list)
        .vertical_scrollbar(handle)
}

/// How long the wheel must be still before a wheel-stepped number is committed.
pub const WHEEL_SETTLE: Duration = Duration::from_millis(450);

/// Pending wheel commits, one per box. A newer tick for a box replaces its older commit, and
/// a commit leaves the registry exactly once: when its timer fires still current, or when
/// `take_all` flushes it early.
pub struct Pending<K, C> {
    map: HashMap<K, (u64, C)>,
    next: u64,
}

impl<K, C> Default for Pending<K, C> {
    fn default() -> Self {
        Pending { map: HashMap::new(), next: 0 }
    }
}

impl<K: std::hash::Hash + Eq, C> Pending<K, C> {
    /// Registers (or replaces) the box's pending commit; returns its tick.
    pub fn arm(&mut self, key: K, commit: C) -> u64 {
        self.next += 1;
        self.map.insert(key, (self.next, commit));
        self.next
    }

    /// The timer for `tick` fired: the commit if no later tick or flush replaced it.
    pub fn fire(&mut self, key: &K, tick: u64) -> Option<C> {
        match self.map.get(key) {
            Some((t, _)) if *t == tick => self.map.remove(key).map(|(_, c)| c),
            _ => None,
        }
    }

    /// Every pending commit, removed (their timers then find nothing and do nothing).
    pub fn take_all(&mut self) -> Vec<C> {
        self.map.drain().map(|(_, (_, c))| c).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

type WheelCommit = Rc<dyn Fn(&mut Window, &mut App)>;

thread_local! {
    static WHEEL_PENDING: RefCell<Pending<EntityId, WheelCommit>> = RefCell::default();
}

/// Whether a wheel-stepped value is still waiting to be committed.
pub fn wheel_pending() -> bool {
    WHEEL_PENDING.with(|p| !p.borrow().is_empty())
}

/// Commits every pending wheel value now. Call it before anything that reads, saves, undoes
/// or leaves what the boxes show (undo, redo, save, page and slot switch). Not from inside an
/// update of a view whose commit it may run: defer first.
pub fn flush_wheel(window: &mut Window, cx: &mut App) {
    let all = WHEEL_PENDING.with(|p| p.borrow_mut().take_all());
    for commit in all {
        commit(window, cx);
    }
}

/// Steps a typed number by one, keeping a `0x` form when the box holds one. `None` when the
/// text is not a number, is outside `range` (left as typed), or is already at its end.
pub fn wheel_step(text: &str, up: bool, range: &RangeInclusive<i64>) -> Option<String> {
    let t = text.trim();
    let hex = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X"));
    let cur = match hex {
        Some(h) => i64::from_str_radix(h, 16).ok()?,
        None => t.parse::<i64>().ok()?,
    };
    if !range.contains(&cur) {
        return None;
    }
    let next = if up { cur.saturating_add(1) } else { cur.saturating_sub(1) };
    if next == cur || !range.contains(&next) {
        return None;
    }
    Some(match hex {
        Some(_) => format!("0x{next:x}"),
        None => next.to_string(),
    })
}

/// What a wheel event over a number box does.
#[derive(Debug, PartialEq, Eq)]
pub enum WheelAction {
    /// Step the value and keep the page from scrolling.
    Step,
    /// Leave the value alone; the page scrolls as usual.
    PassThrough,
}

/// Only a focused, enabled box with a real wheel delta steps; every other case passes through.
pub fn wheel_action(focused: bool, enabled: bool, has_delta: bool) -> WheelAction {
    if focused && enabled && has_delta { WheelAction::Step } else { WheelAction::PassThrough }
}

/// A number box that the mouse wheel steps (only while it has focus) (see the module notes). `commit` is the box's
/// normal commit (the one Enter runs); it gets the window back after the wheel settles.
pub fn wheel_number(
    input: &Entity<InputState>,
    range: RangeInclusive<i64>,
    enabled: bool,
    commit: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let state = input.clone();
    let commit: WheelCommit = Rc::new(commit);
    div()
        .on_scroll(move |ev: &ScrollEvent, window, cx| {
            let dy = ev.delta.pixel_delta(gpui_kit::px(16.0)).y;
            let focused = state.read(cx).focus_handle(cx).is_focused(window);
            if wheel_action(focused, enabled, dy != gpui_kit::px(0.0)) == WheelAction::PassThrough {
                return;
            }
            cx.stop_propagation();
            let text = state.read(cx).value().to_string();
            let Some(next) = wheel_step(&text, dy > gpui_kit::px(0.0), &range) else {
                return;
            };
            state.update(cx, |i, cx| i.set_value(next, window, cx));
            let id = state.entity_id();
            let tick = WHEEL_PENDING.with(|p| p.borrow_mut().arm(id, commit.clone()));
            let handle = window.window_handle();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(WHEEL_SETTLE).await;
                if let Some(commit) = WHEEL_PENDING.with(|p| p.borrow_mut().fire(&id, tick)) {
                    let _ = handle.update(cx, |_, window, cx| commit(window, cx));
                }
            })
            .detach();
        })
        .child(Input::new(input).disabled(!enabled))
}

/// The content column: left-aligned, padded on the shared inset, capped at `width`.
pub fn content(width: Width) -> Div {
    v_flex()
        .w_full()
        .max_w(width.max())
        .px_6()
        .py_5()
        .gap_6()
}

/// A titled card that groups related rows (a GroupBox with the fill surface).
pub fn section(cx: &App, title: impl Into<SharedString>) -> Section {
    Section {
        title: title.into(),
        aside: None,
        rows: Vec::new(),
        footer: None,
        muted: cx.theme().muted_foreground,
    }
}

#[derive(IntoElement)]
pub struct Section {
    title: SharedString,
    aside: Option<AnyElement>,
    rows: Vec<AnyElement>,
    footer: Option<AnyElement>,
    muted: gpui_kit::Hsla,
}

impl Section {
    /// Something shown on the trailing edge of the section title (a summary, a tag).
    pub fn aside(mut self, e: impl IntoElement) -> Self {
        self.aside = Some(e.into_any_element());
        self
    }

    /// A row at the bottom of the card, above a hairline (notes and section commands).
    pub fn footer(mut self, e: impl IntoElement) -> Self {
        self.footer = Some(e.into_any_element());
        self
    }
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

impl RenderOnce for Section {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let title = h_flex()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .child(self.title),
            )
            .children(self.aside);
        let mut body = v_flex()
            .gap_3()
            .p_4()
            .rounded(cx.theme().radius_lg)
            .bg(cx.theme().group_box)
            .text_color(cx.theme().group_box_foreground)
            .border_1()
            .border_color(cx.theme().border)
            .children(self.rows);
        if let Some(f) = self.footer {
            body = body.child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_sm()
                    .text_color(self.muted)
                    .child(f),
            );
        }
        v_flex().gap_2().child(title).child(body)
    }
}

/// A labelled control on the shared label column. The label is centred on the control's
/// frame; help and messages go under the control, in its column.
pub fn form_row(label: impl Into<SharedString>, control: impl IntoElement) -> FormRow {
    FormRow {
        label: label.into(),
        control: control.into_any_element(),
        notes: Vec::new(),
        label_width: LABEL_WIDTH,
    }
}

enum Note {
    Help(SharedString),
    Error(SharedString),
    Warning(SharedString),
}

#[derive(IntoElement)]
pub struct FormRow {
    label: SharedString,
    control: AnyElement,
    notes: Vec<Note>,
    label_width: Rems,
}

impl FormRow {
    /// A narrower label column for rows whose label is short and sits beside other controls.
    pub fn label_width(mut self, w: Rems) -> Self {
        self.label_width = w;
        self
    }

    /// Muted help text under the control.
    pub fn help(mut self, t: impl Into<SharedString>) -> Self {
        self.notes.push(Note::Help(t.into()));
        self
    }

    /// A refusal or bad input, under the control (no-op on `None`).
    pub fn error(mut self, t: Option<impl Into<SharedString>>) -> Self {
        if let Some(t) = t {
            self.notes.push(Note::Error(t.into()));
        }
        self
    }

    /// A warning under the control (no-op on `None`).
    pub fn warning(mut self, t: Option<impl Into<SharedString>>) -> Self {
        if let Some(t) = t {
            self.notes.push(Note::Warning(t.into()));
        }
        self
    }
}

impl RenderOnce for FormRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let notes = self.notes.into_iter().map(|n| match n {
            Note::Help(t) => help_text(cx, t).into_any_element(),
            Note::Error(t) => inline_error(cx, t).into_any_element(),
            Note::Warning(t) => inline_warning(cx, t).into_any_element(),
        });
        h_flex()
            .items_start()
            .gap_4()
            .child(
                h_flex()
                    .flex_none()
                    .w(self.label_width)
                    .min_h_8()
                    .text_sm()
                    .child(self.label),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(h_flex().min_h_8().gap_2().child(self.control))
                    .children(notes),
            )
    }
}

/// A read-only value in the form-row columns.
pub fn readout(cx: &App, label: impl Into<SharedString>, value: impl IntoElement) -> FormRow {
    form_row(label, div().text_sm().text_color(cx.theme().foreground).child(value))
}

/// Muted explanatory text.
pub fn help_text(cx: &App, t: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(t.into())
}

fn message(color: gpui_kit::Hsla, icon: IconName, t: SharedString) -> Div {
    h_flex()
        .items_start()
        .gap_1p5()
        .text_xs()
        .text_color(color)
        .child(div().pt_0p5().child(Icon::new(icon).size_3p5()))
        .child(div().flex_1().min_w_0().child(t))
}

/// An inline error near the control it is about (icon + text, never colour alone).
pub fn inline_error(cx: &App, msg: impl Into<SharedString>) -> Div {
    message(cx.theme().danger, IconName::CircleX, msg.into())
}

/// An inline warning near what it is about.
pub fn inline_warning(cx: &App, msg: impl Into<SharedString>) -> Div {
    message(cx.theme().warning, IconName::TriangleAlert, msg.into())
}

/// A neutral short tag (state or classification), e.g. `withdrawn`.
pub fn tag(t: impl Into<SharedString>) -> Tag {
    Tag::secondary().xsmall().child(t.into())
}

/// A warning tag for a stored value outside the rules (e.g. `above level`).
pub fn warning_tag(t: impl Into<SharedString>) -> Tag {
    Tag::warning().xsmall().child(t.into())
}

/// The badge shown next to inferred values.
pub fn inferred_badge() -> Tag {
    Tag::secondary().outline().xsmall().child("inferred")
}

/// A row in a selectable list: the selected row uses the list-active fill and a stronger
/// weight; hover is a lighter fill. Add the row's content as children.
pub fn selectable_row(cx: &App, id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    let hover = cx.theme().list_hover;
    h_flex()
        .id(id)
        .gap_2()
        .px_2()
        .py_1p5()
        .rounded(cx.theme().radius)
        .text_sm()
        .when(selected, |d| {
            d.bg(cx.theme().list_active)
                .border_1()
                .border_color(cx.theme().list_active_border)
                .font_medium()
        })
        .when(!selected, |d| d.border_1().border_color(gpui_kit::transparent_black()).hover(move |s| s.bg(hover)))
}

/// Shown when a list or pane has nothing to show: what is missing and what to do.
pub fn empty_state(
    cx: &App,
    icon: IconName,
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> Div {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .p_8()
        .child(
            Icon::new(icon)
                .size_8()
                .text_color(cx.theme().muted_foreground),
        )
        .child(div().text_base().font_medium().child(title.into()))
        .child(
            div()
                .max_w(rems(24.0))
                .text_center()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(text.into()),
        )
}

use gpui_kit::prelude::FluentBuilder as _;

/// Parses `#rrggbb` into a colour (theme layer: the user's accent choice).
pub fn parse_hex(s: &str) -> Option<gpui_kit::Hsla> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16)
        .ok()
        .map(|v| gpui_kit::rgb(v).into())
}

/// Puts the accent colour (if valid) on the theme's primary colour, and keeps scrollbars
/// always visible (run after every theme change).
pub fn apply_accent(accent: Option<&str>, cx: &mut App) {
    Theme::update(cx, |t| t.scrollbar_mode = ScrollbarMode::Always);
    if let Some(c) = accent.and_then(parse_hex) {
        Theme::update(cx, |t| {
            t.colors.primary = c;
            t.colors.button_primary = c;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Pending, WheelAction, wheel_action, wheel_step};

    #[test]
    fn wheel_step_survives_extremes() {
        let max = i64::MAX.to_string();
        assert_eq!(wheel_step(&max, true, &(0..=i64::MAX)), None);
        assert_eq!(wheel_step(&i64::MIN.to_string(), false, &(i64::MIN..=0)), None);
        assert_eq!(wheel_step("-5", true, &(0..=10)), None);
        assert_eq!(wheel_step("11", true, &(0..=10)), None);
        assert_eq!(wheel_step("0x7fffffffffffffff", true, &(0..=i64::MAX)), None);
    }

    #[test]
    fn newer_tick_replaces_older_commit() {
        let mut p: Pending<u32, &str> = Pending::default();
        let t1 = p.arm(1, "a");
        let t2 = p.arm(1, "b");
        assert_eq!(p.fire(&1, t1), None);
        assert_eq!(p.fire(&1, t2), Some("b"));
        assert!(p.is_empty());
    }

    #[test]
    fn flush_takes_everything_and_timers_then_do_nothing() {
        let mut p: Pending<u32, &str> = Pending::default();
        let t1 = p.arm(1, "a");
        let t2 = p.arm(2, "b");
        let mut all = p.take_all();
        all.sort();
        assert_eq!(all, vec!["a", "b"]);
        assert!(p.is_empty());
        assert_eq!(p.fire(&1, t1), None);
        assert_eq!(p.fire(&2, t2), None);
        // A wheel after the flush starts a fresh commit.
        let t3 = p.arm(1, "c");
        assert_eq!(p.fire(&1, t3), Some("c"));
    }

    #[test]
    fn a_commit_runs_once() {
        let mut p: Pending<u32, &str> = Pending::default();
        let t = p.arm(1, "a");
        assert_eq!(p.fire(&1, t), Some("a"));
        assert!(p.take_all().is_empty());
    }

    #[test]
    fn wheel_only_steps_when_focused() {
        assert_eq!(wheel_action(true, true, true), WheelAction::Step);
        assert_eq!(wheel_action(false, true, true), WheelAction::PassThrough);
        assert_eq!(wheel_action(true, false, true), WheelAction::PassThrough);
        assert_eq!(wheel_action(true, true, false), WheelAction::PassThrough);
    }

    #[test]
    fn wheel_steps_by_one_within_range() {
        assert_eq!(wheel_step("5", true, &(0..=10)).as_deref(), Some("6"));
        assert_eq!(wheel_step(" 5 ", false, &(0..=10)).as_deref(), Some("4"));
        assert_eq!(wheel_step("10", true, &(0..=10)), None);
        assert_eq!(wheel_step("0", false, &(0..=10)), None);
        assert_eq!(wheel_step("12", false, &(0..=10)), None);
        assert_eq!(wheel_step("abc", true, &(0..=10)), None);
        assert_eq!(wheel_step("", true, &(0..=10)), None);
        assert_eq!(wheel_step("0xff", true, &(0..=1000)).as_deref(), Some("0x100"));
    }
}
