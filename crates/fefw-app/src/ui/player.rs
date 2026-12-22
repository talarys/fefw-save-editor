//! The Player page: route header, wallet fields and run settings.
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Window,
    div, px,
};
use gpui_kit::component::{ActiveTheme, Disableable};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState};

use super::shell::{AppModel, Page};
use super::widgets::{inline_error, wheel_number};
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
        let muted = cx.theme().muted_foreground;
        let Some((_, v)) = self.view(cx) else {
            return div().p_4().child("No save is open").into_any_element();
        };
        let mut col = div().p_4().flex().flex_col().gap_3();
        let at = match (v.part, v.chapter) {
            (Some(p), Some(c)) => format!("Part {p}, chapter {c}"),
            _ => "Part and chapter unknown".to_string(),
        };
        col = col.child(div().text_lg().child(format!("{} \u{b7} {at}", v.lord)));
        if v.wallet.is_none() {
            col = col.child("This save's wallet could not be located.");
        }
        for (i, (f, label)) in FIELDS.iter().enumerate() {
            if matches!(f, Field::Playthrough) {
                continue;
            }
            col = col.child(self.num_row(i, label, v.wallet.is_some(), cx));
        }
        col = col.child(div().text_lg().child("Run settings"));
        match v.settings {
            None => col = col.child("This save's run settings could not be located."),
            Some(s) => {
                col = col
                    .child(self.choice_row(
                        "Difficulty",
                        "pl-diff",
                        SettingsField::Difficulty,
                        options(DIFFICULTIES, Some(s.difficulty)),
                        s.difficulty,
                        cx,
                    ))
                    .child(self.choice_row(
                        "Mode",
                        "pl-mode",
                        SettingsField::Mode,
                        options(MODES, Some(s.mode)),
                        s.mode,
                        cx,
                    ))
                    .child(self.num_row(3, FIELDS[3].1, true, cx))
                    .child(div().text_sm().text_color(muted).child(SETTINGS_NOTE));
            }
        }
        if let Some(e) = &self.notice {
            col = col.child(inline_error(cx, e.clone()));
        }
        col.into_any_element()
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
        let mut col = div().flex().flex_col().child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().w(px(120.0)).child(label))
                .child({
                    let view = cx.entity().downgrade();
                    let range = if i == 3 { 0..=255 } else { 0..=i64::from(u32::MAX) };
                    wheel_number(&n.input, range, enabled, move |window, cx| {
                        let _ = view.update(cx, |v, cx| v.commit(i, window, cx));
                    })
                    .w(px(160.0))
                })
                .child(
                    Button::new(("pl-set", i))
                        .label("Set")
                        .disabled(!enabled)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            // force a commit even when the text equals the synced text
                            this.nums[i].synced = "\u{0}".into();
                            this.commit(i, window, cx)
                        })),
                ),
        );
        if let Some(e) = &n.error {
            col = col.child(inline_error(cx, e.clone()));
        }
        col
    }

    fn choice_row(
        &self,
        label: &'static str,
        id: &'static str,
        f: SettingsField,
        opts: Vec<(u8, String)>,
        current: u8,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(120.0)).child(label));
        for (v, text) in opts {
            let b = Button::new((id, usize::from(v))).label(text).on_click(
                cx.listener(move |this, _, window, cx| this.pick(f, v, window, cx)),
            );
            row = row.child(if v == current { b.primary() } else { b });
        }
        row
    }
}
