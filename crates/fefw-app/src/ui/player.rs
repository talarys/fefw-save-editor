//! The Player page: route header, wallet fields and run settings.
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Window,
    div,
};
use gpui_kit::component::{Disableable, IconName, Selectable, Sizable};
use gpui_kit::component::button::{Button, ButtonGroup};
use gpui_kit::component::input::{InputEvent, InputState};

use super::shell::{AppModel, Page};
use super::widgets::{
    VALUE_WIDTH, Width, content, empty_state, form_row, inline_error, inline_warning, page,
    page_header, scroll_area, section, wheel_number,
};
use crate::model::player::{
    DIFFICULTIES, MODES, PlayerView, SETTINGS_NOTE, SettingsField, WalletField, options,
    parse_playthrough, player_view, set_settings_field, set_wallet_field,
};
use crate::model::state::AppState;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Wallet(WalletField),
    Playthrough,
}

const FIELDS: [(Field, &str); 4] = [
    (Field::Wallet(WalletField::Gold), "Gold"),
    (Field::Wallet(WalletField::Renown), "Renown EXP"),
    (Field::Wallet(WalletField::Karma), "Karma shards"),
    (Field::Playthrough, "Playthrough"),
];

struct Num {
    input: Entity<InputState>,
    synced: String,
    error: Option<String>,
}

pub struct PlayerPage {
    model: Entity<AppModel>,
    nums: Vec<Num>,
    slot: Option<usize>,
    away: bool,
    notice: Option<String>,
    _subs: Vec<Subscription>,
}

fn want_text(v: &PlayerView, f: Field) -> String {
    match f {
        Field::Wallet(w) => v.wallet.map(|w2| match w {
            WalletField::Gold => w2.gold,
            WalletField::Renown => w2.renown,
            WalletField::Karma => w2.karma,
        }),
        Field::Playthrough => v.settings.map(|s| u32::from(s.playthrough)),
    }
    .map(|n| n.to_string())
    .unwrap_or_default()
}

impl PlayerPage {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subs = Vec::new();
        let mut nums = Vec::new();
        for (i, _) in FIELDS.iter().enumerate() {
            let input = cx.new(|cx| InputState::new(window, cx));
            subs.push(cx.subscribe_in(&input, window, move |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.commit(i, window, cx);
                }
            }));
            nums.push(Num {
                input,
                synced: String::new(),
                error: None,
            });
        }
        subs.push(cx.observe_in(&model, window, |this, _, window, cx| this.sync(window, cx)));
        PlayerPage {
            model,
            nums,
            slot: None,
            away: true,
            notice: None,
            _subs: subs,
        }
    }

    fn view(&self, cx: &gpui_kit::App) -> Option<(usize, PlayerView)> {
        self.model
            .read(cx)
            .state
            .as_ref()
            .map(|st| (st.slot, player_view(&st.session, st.slot)))
    }

    /// Rewrites a field only when the stored value changed or the slot/page changed, so text
    /// being typed is not overwritten.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.read(cx).page != Page::Player {
            self.away = true;
            return;
        }
        let Some((slot, v)) = self.view(cx) else {
            return;
        };
        let mut force = std::mem::take(&mut self.away);
        if self.slot != Some(slot) {
            self.slot = Some(slot);
            self.notice = None;
            force = true;
        }
        for (i, (f, _)) in FIELDS.iter().enumerate() {
            let want = want_text(&v, *f);
            let n = &mut self.nums[i];
            if force || want != n.synced {
                n.input.update(cx, |s, cx| s.set_value(want.clone(), window, cx));
                n.synced = want;
                n.error = None;
            }
        }
        cx.notify();
    }

    fn run(
        &mut self,
        f: impl FnOnce(&mut AppState, usize) -> Result<(), String>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(slot) = self.slot else {
            return Err("No save is open".into());
        };
        let r = self.model.update(cx, |m, cx| {
            let r = match m.state.as_mut() {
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

    fn commit(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.nums[i].input.read(cx).value().to_string();
        if text == self.nums[i].synced {
            return;
        }
        let r = match FIELDS[i].0 {
            Field::Wallet(w) => self.run(move |st, slot| set_wallet_field(st, slot, w, &text), cx),
            Field::Playthrough => parse_playthrough(&text).and_then(|v| {
                self.run(
                    move |st, slot| set_settings_field(st, slot, SettingsField::Playthrough, v),
                    cx,
                )
            }),
        };
        self.nums[i].error = r.err();
        self.notice = None;
        if self.nums[i].error.is_none() {
            self.nums[i].synced = "\u{0}".into(); // rewrite from the stored value
        }
        self.sync(window, cx);
    }

    fn pick(&mut self, f: SettingsField, v: u8, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.run(move |st, slot| set_settings_field(st, slot, f, v), cx);
        self.sync(window, cx);
    }
}

impl Render for PlayerPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((_, v)) = self.view(cx) else {
            return page(cx)
                .child(empty_state(cx, IconName::FolderOpen, "No save open", "Open a save folder to edit the run."))
                .into_any_element();
        };
        let at = match (v.part, v.chapter) {
            (Some(p), Some(c)) => format!("Part {p}, chapter {c}"),
            _ => "Part and chapter unknown".to_string(),
        };
        let mut run = section(cx, "Run");
        if v.wallet.is_none() {
            run = run.child(inline_warning(cx, "This save's wallet could not be located."));
        }
        for (i, (f, label)) in FIELDS.iter().enumerate() {
            let enabled = if matches!(f, Field::Playthrough) {
                v.settings.is_some()
            } else {
                v.wallet.is_some()
            };
            run = run.child(self.num_row(i, label, enabled, cx));
        }
        let mut settings = section(cx, "Run settings");
        match v.settings {
            None => {
                settings = settings.child(inline_warning(
                    cx,
                    "This save's run settings could not be located.",
                ));
            }
            Some(s) => {
                settings = settings
                    .child(form_row(
                        "Difficulty",
                        self.choice(
                            "pl-diff",
                            SettingsField::Difficulty,
                            options(DIFFICULTIES, Some(s.difficulty)),
                            s.difficulty,
                            cx,
                        ),
                    ))
                    .child(form_row(
                        "Mode",
                        self.choice(
                            "pl-mode",
                            SettingsField::Mode,
                            options(MODES, Some(s.mode)),
                            s.mode,
                            cx,
                        ),
                    ))
                    .footer(SETTINGS_NOTE);
            }
        }
        let mut body = content(Width::Form).child(run).child(settings);
        if let Some(e) = &self.notice {
            body = body.child(inline_error(cx, e.clone()));
        }
        page(cx)
            .child(page_header(cx, v.lord.clone(), Some(at.into()), div()))
            .child(scroll_area("player").child(body))
            .into_any_element()
    }
}

impl PlayerPage {
    fn num_row(
        &self,
        i: usize,
        label: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let n = &self.nums[i];
        let view = cx.entity().downgrade();
        let range = if i == 3 { 0..=255 } else { 0..=i64::from(u32::MAX) };
        let control = gpui_kit::component::h_flex()
            .gap_2()
            .child(
                wheel_number(&n.input, range, enabled, move |window, cx| {
                    let _ = view.update(cx, |v, cx| v.commit(i, window, cx));
                })
                .w(VALUE_WIDTH * 2.0),
            )
            .child(
                Button::new(("pl-set", i))
                    .small()
                    .label("Set")
                    .disabled(!enabled)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        // force a commit even when the text equals the synced text
                        this.nums[i].synced = "\u{0}".into();
                        this.commit(i, window, cx)
                    })),
            );
        form_row(label, control).error(n.error.clone())
    }

    /// A segmented control: the current value is the selected segment.
    fn choice(
        &self,
        id: &'static str,
        f: SettingsField,
        opts: Vec<(u8, String)>,
        current: u8,
        cx: &mut Context<Self>,
    ) -> ButtonGroup {
        let mut g = ButtonGroup::new(id).small().outline();
        for (v, text) in opts {
            g = g.child(
                Button::new((id, usize::from(v)))
                    .label(text)
                    .selected(v == current)
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(f, v, window, cx))),
            );
        }
        g
    }
}
