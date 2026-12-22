//! The window: top bar, sidebar, page area, status bar, banners, dialogs and commands.
use std::path::{Path, PathBuf};
use std::rc::Rc;

use fefw_data::{Names, Sources};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable, StyledExt, Theme, TitleBar, WindowExt,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, Render, StatefulInteractiveElement, Styled, Subscription, Window, div, rems,
};

use super::actions::{Find, NextPage, Redo, Reload, Save, Undo};
use super::settings;
use super::convoy::ConvoyView;
use super::flags::FlagsView;
use super::player::PlayerPage;
use super::supports::SupportsView;
use super::units::UnitsView;
use super::widgets::{
    apply_accent, empty_state, flush_wheel, help_text, selectable_row, wheel_pending,
};
use crate::model::config::{
    self, Args, Config, DEFAULT_INI, app_dir, eden_roots, eden_save_dirs, find_save_dir,
    recomp_candidates,
};
use crate::model::messages::{status_names, unsaved_text};
use crate::model::stats::parse_per_level;
use crate::model::slots::slot_entries;
use crate::model::state::{AppState, Banner, Loaded, SaveOutcome, game_running, load, save_flow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Units,
    Convoy,
    Player,
    Supports,
    Flags,
    Settings,
}

impl Page {
    pub const ALL: [Page; 6] = [
        Page::Units,
        Page::Convoy,
        Page::Player,
        Page::Supports,
        Page::Flags,
        Page::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Units => "Units",
            Page::Convoy => "Convoy",
            Page::Player => "Player",
            Page::Supports => "Supports",
            Page::Flags => "Flags",
            Page::Settings => "Settings",
        }
    }

    /// The sidebar icon (one Lucide family, bundled by gpui-kit).
    pub fn icon(self) -> IconName {
        match self {
            Page::Units => IconName::User,
            Page::Convoy => IconName::Inbox,
            Page::Player => IconName::Map,
            Page::Supports => IconName::Heart,
            Page::Flags => IconName::BookOpen,
            Page::Settings => IconName::Settings,
        }
    }

    fn next(self) -> Page {
        let i = Page::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Page::ALL[(i + 1) % Page::ALL.len()]
    }
}

/// Everything the views read; one entity shared by the shell and (later) the pages.
pub struct AppModel {
    pub state: Option<AppState>,
    pub config: Config,
    pub args: Args,
    pub page: Page,
    pub loading: bool,
    pub dir: Option<PathBuf>,
    /// A load failure shown instead of the pages.
    pub error: Option<String>,
    pub busy_names: bool,
}

type DialogAction = Rc<dyn Fn(&mut Window, &mut App)>;

/// A button in a dialog.
#[derive(Clone)]
pub struct Choice {
    pub label: &'static str,
    pub primary: bool,
    /// Destructive result (drops edits): danger styling.
    pub danger: bool,
    pub action: DialogAction,
}

impl Choice {
    pub fn new(
        label: &'static str,
        primary: bool,
        action: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Choice {
        Choice {
            label,
            primary,
            danger: false,
            action: Rc::new(action),
        }
    }

    /// Marks the choice as destructive.
    pub fn danger(mut self) -> Choice {
        self.danger = true;
        self
    }

    pub fn cancel() -> Choice {
        Choice::new("Cancel", false, |_, _| {})
    }
}

/// Opens a dialog with a message and buttons; every button closes the dialog first.
/// Escape closes it like Cancel; the kit's Root returns focus to where it was.
pub fn ask(window: &mut Window, cx: &mut App, title: &str, text: String, choices: Vec<Choice>) {
    let title = title.to_string();
    window.open_dialog(cx, move |dialog, window, _| {
        let row = choices
            .iter()
            .cloned()
            .fold(h_flex().gap_2().justify_end(), |row, c| {
                let action = c.action.clone();
                let b = Button::new(c.label)
                    .label(c.label)
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        action(window, cx);
                    });
                row.child(if c.danger {
                    b.danger()
                } else if c.primary {
                    b.primary()
                } else {
                    b
                })
            });
        dialog
            .w(rems(28.0).to_pixels(window.rem_size()))
            .title(div().font_semibold().child(title.clone()))
            .child(div().text_sm().child(text.clone()))
            .footer(row)
    });
}

/// The dump to build names from: `--ini`, else the picked ini, else the usual places.
pub fn sources(args: &Args, cfg: &Config) -> Option<Sources> {
    let ok = |s: Sources| s.romfs.join("GameData").is_dir().then_some(s);
    if let Some(i) = &args.ini {
        return Sources::from_ini(i).ok().and_then(ok);
    }
    if let Some(s) = cfg
        .ini
        .as_deref()
        .and_then(|i| Sources::from_ini(i).ok())
        .and_then(ok)
    {
        return Some(s);
    }
    Sources::find(Some(Path::new(DEFAULT_INI)))
}

fn discover(args: &Args, cfg: &Config) -> Option<PathBuf> {
    find_save_dir(args, cfg, &recomp_candidates(args))
        .or_else(|| eden_save_dirs(&eden_roots()).into_iter().next())
}

#[derive(Clone, Copy)]
enum Pick {
    SaveFolder,
    RecompFolder,
}

pub struct Shell {
    pub model: Entity<AppModel>,
    units: Entity<UnitsView>,
    convoy: Entity<ConvoyView>,
    player: Entity<PlayerPage>,
    supports: Entity<SupportsView>,
    flags: Entity<FlagsView>,
    focus: FocusHandle,
    /// Settings: the points-per-level input and its refusal message.
    pub per_level: Entity<InputState>,
    pub per_level_error: Option<String>,
    _subs: Vec<Subscription>,
}

impl Shell {
    pub fn new(args: Args, cfg: Config, window: &mut Window, cx: &mut Context<Self>) -> Shell {
        let start = discover(&args, &cfg);
        let per_level_text = cfg.budget().per_level.to_string();
        let model = cx.new(|_| AppModel {
            state: None,
            config: cfg,
            args,
            page: std::env::var("FEFW_START_PAGE")
                .ok()
                .and_then(|n| Page::ALL.into_iter().find(|p| p.title().eq_ignore_ascii_case(&n)))
                .unwrap_or(Page::Units),
            loading: false,
            dir: None,
            error: None,
            busy_names: false,
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);

        let m = model.clone();
        window.on_window_should_close(cx, move |window, cx| {
            let n = m.read(cx).state.as_ref().map_or(0, AppState::dirty_count);
            if n == 0 {
                return true;
            }
            if !window.has_active_dialog(cx) {
                ask(
                    window,
                    cx,
                    "Quit without saving?",
                    format!("The changes in {n} slot(s) will be lost."),
                    vec![
                        Choice::new("Quit without saving", false, |_, cx| cx.quit()).danger(),
                        Choice::cancel(),
                    ],
                );
            }
            false
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.model.update(cx, |m, cx| {
                    if let Some(st) = m.state.as_mut() {
                        st.on_focus();
                        cx.notify();
                    }
                });
            }
        });

        let units = cx.new(|cx| UnitsView::new(model.clone(), window, cx));
        let convoy = cx.new(|cx| ConvoyView::new(model.clone(), window, cx));
        let player = cx.new(|cx| PlayerPage::new(model.clone(), window, cx));
        let supports = cx.new(|cx| SupportsView::new(model.clone(), window, cx));
        let flags = cx.new(|cx| FlagsView::new(model.clone(), window, cx));
        let per_level = cx.new(|cx| InputState::new(window, cx).default_value(per_level_text));
        let per_level_sub =
            cx.subscribe_in(&per_level, window, |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.commit_per_level(matches!(e, InputEvent::Blur), window, cx);
                }
            });
        let mut shell = Shell {
            model,
            units,
            convoy,
            player,
            supports,
            flags,
            focus,
            per_level,
            per_level_error: None,
            _subs: vec![activation, per_level_sub],
        };
        match start {
            Some(dir) => shell.load_dir(dir, window, cx),
            None => shell.pick(Pick::SaveFolder, window, cx),
        }
        shell
    }

    fn store_config(m: &mut AppModel) {
        if let Some(d) = app_dir()
            && let Err(e) = m.config.store(&d)
        {
            let msg = format!("Could not store settings: {e}");
            match m.state.as_mut() {
                Some(st) => st.status = msg,
                None => m.error = Some(msg),
            }
        }
    }

    pub fn load_dir(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let (src, cache) = self.model.update(cx, |m, cx| {
            m.loading = true;
            m.error = None;
            cx.notify();
            (
                sources(&m.args, &m.config),
                fefw_data::sources::default_cache_dir(),
            )
        });
        let d = dir.clone();
        let task = cx
            .background_executor()
            .spawn(async move { load(&d, src, cache) });
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            this.update_in(cx, |this, _, cx| this.loaded(dir, r, cx)).ok();
        })
        .detach();
    }

    fn loaded(&mut self, dir: PathBuf, r: Result<Loaded, String>, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.loading = false;
            match r {
                Ok(l) => {
                    let mut st = AppState::new(l);
                    st.budget = m.config.budget();
                    m.state = Some(st);
                    m.config.last_dir = Some(dir.clone());
                    m.dir = Some(dir);
                    Shell::store_config(m);
                }
                Err(e) => m.error = Some(e),
            }
            cx.notify();
        });
    }

    fn pick(&mut self, kind: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                match kind {
                    Pick::SaveFolder => "Pick the save folder",
                    Pick::RecompFolder => "Pick the recomp folder (the one with fefw.ini)",
                }
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                this.update(cx, |this, cx| {
                    this.model.update(cx, |m, cx| {
                        if m.state.is_none() && m.error.is_none() {
                            m.error = Some("No save folder chosen.".into());
                        }
                        cx.notify();
                    });
                })
                .ok();
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update_in(cx, |this, window, cx| match kind {
                Pick::SaveFolder => this.load_dir(path, window, cx),
                Pick::RecompFolder => {
                    this.model.update(cx, |m, _| {
                        m.config.ini = Some(path.join("fefw.ini"));
                        Shell::store_config(m);
                    });
                    this.rebuild_names(window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn pick_recomp_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(Pick::RecompFolder, window, cx);
    }

    pub fn dirty(&self, cx: &App) -> usize {
        self.model
            .read(cx)
            .state
            .as_ref()
            .map_or(0, AppState::dirty_count)
    }

    /// Changing the save folder drops edits, so it asks first when there are any.
    pub fn change_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.dirty(cx);
        if n == 0 {
            return self.pick(Pick::SaveFolder, window, cx);
        }
        let this = cx.entity();
        ask(
            window,
            cx,
            "Discard unsaved changes?",
            format!("Changing the folder drops the changes in {n} slot(s)."),
            vec![
                Choice::new("Discard changes", false, move |window, cx| {
                    this.update(cx, |s, cx| s.pick(Pick::SaveFolder, window, cx));
                })
                .danger(),
                Choice::cancel(),
            ],
        );
    }

    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.dirty(cx);
        let this = cx.entity();
        if n == 0 {
            return self.reload_now(cx);
        }
        ask(
            window,
            cx,
            "Reload from disk?",
            format!("Reloading drops the changes in {n} slot(s)."),
            vec![
                Choice::new("Reload", false, move |_, cx| {
                    this.update(cx, |s, cx| s.reload_now(cx));
                })
                .danger(),
                Choice::cancel(),
            ],
        );
    }

    fn reload_changed_now(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            if let Some(st) = m.state.as_mut()
                && let Err(e) = st.reload_changed()
            {
                st.status = e;
            }
            cx.notify();
        });
    }

    fn reload_now(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            if let (Some(st), Some(dir)) = (m.state.as_mut(), m.dir.clone())
                && let Err(e) = st.reload_all(&dir)
            {
                st.status = e;
            }
            cx.notify();
        });
    }

    pub fn save(
        &mut self,
        confirmed_running: bool,
        overwrite: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let running = game_running();
        let outcome = self.model.update(cx, |m, cx| {
            let o = m
                .state
                .as_mut()
                .map(|st| save_flow(st, running, confirmed_running, overwrite));
            cx.notify();
            o
        });
        let this = cx.entity();
        match outcome {
            None => {}
            Some(SaveOutcome::NothingToSave) => self.set_status("Nothing to save", cx),
            Some(SaveOutcome::Saved(r)) => {
                let slots: Vec<&str> = r.saved.iter().map(|(n, _)| n.as_str()).collect();
                let backups: Vec<&str> =
                    r.saved.iter().filter_map(|(_, b)| b.as_deref()).collect();
                let text = format!(
                    "Saved {} \u{b7} backup {}",
                    slots.join(", "),
                    backups.join(", ")
                );
                self.set_status(&text, cx);
            }
            Some(SaveOutcome::GameRunning) => ask(
                window,
                cx,
                "Save while the game is running?",
                "The game can overwrite the slots or read them while they are being written.".into(),
                vec![
                    Choice::new("Save anyway", true, move |window, cx| {
                        this.update(cx, |s, cx| s.save(true, false, window, cx));
                    }),
                    Choice::cancel(),
                ],
            ),
            Some(SaveOutcome::ChangedOnDisk(names)) => {
                let (a, b) = (this.clone(), this);
                ask(
                    window,
                    cx,
                    "Slots changed on disk",
                    format!(
                        "The game wrote these slots after they were loaded: {}.",
                        names.join(", ")
                    ),
                    vec![
                        Choice::new("Overwrite", false, move |window, cx| {
                            a.update(cx, |s, cx| s.save(confirmed_running, true, window, cx));
                        }),
                        Choice::new("Reload", false, move |window, cx| {
                            let b = b.clone();
                            ask(
                                window,
                                cx,
                                "Reload those slots?",
                                "Your changes to those slots are dropped; other slots keep their edits.".into(),
                                vec![
                                    Choice::new("Discard changes", false, move |_, cx| {
                                        b.update(cx, |s, cx| s.reload_changed_now(cx));
                                    })
                                    .danger(),
                                    Choice::cancel(),
                                ],
                            );
                        }),
                        Choice::cancel(),
                    ],
                );
            }
            Some(SaveOutcome::Failed(m)) => ask(
                window,
                cx,
                "Couldn\u{2019}t save",
                m,
                vec![Choice::new("OK", true, |_, _| {})],
            ),
        }
    }

    fn set_status(&mut self, text: &str, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            if let Some(st) = m.state.as_mut() {
                st.status = text.to_string();
            }
            cx.notify();
        });
    }

    /// Runs `f` after any wheel-stepped value waiting for its commit has been committed, so
    /// undo, redo, save and page changes see (and keep) what the boxes show. The flush runs
    /// deferred, outside this view's update, because commits may update the shell itself.
    fn after_flush(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) {
        if !wheel_pending() {
            return f(self, window, cx);
        }
        let this = cx.entity();
        window.defer(cx, move |window, cx| {
            flush_wheel(window, cx);
            this.update(cx, |s, cx| f(s, window, cx));
        });
    }

    fn undo_flushed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.after_flush(window, cx, |s, _, cx| s.undo(cx));
    }

    fn redo_flushed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.after_flush(window, cx, |s, _, cx| s.redo(cx));
    }

    fn save_flushed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.after_flush(window, cx, |s, window, cx| s.save(false, false, window, cx));
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            if let Some(st) = m.state.as_mut() {
                st.undo();
            }
            cx.notify();
        });
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            if let Some(st) = m.state.as_mut() {
                st.redo();
            }
            cx.notify();
        });
    }

    pub fn set_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.after_flush(window, cx, move |s, _, cx| s.show_page(page, cx));
    }

    fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.page = page;
            cx.notify();
        });
    }

    /// Switches the stat budget and/or its points per level. Never edits a slot.
    pub fn set_budget(&mut self, on: bool, per_level: u16, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.config.stat_budget = on;
            m.config.points_per_level = per_level;
            Shell::store_config(m);
            let b = m.config.budget();
            if let Some(st) = m.state.as_mut() {
                st.budget = b;
            }
            cx.notify();
        });
        cx.notify();
    }

    /// Commits the typed points per level; on a refusal the message shows, and leaving the
    /// field restores the stored number.
    pub(super) fn commit_per_level(&mut self, blur: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.per_level.read(cx).value().to_string();
        let (on, stored) = {
            let c = &self.model.read(cx).config;
            (c.stat_budget, c.budget().per_level)
        };
        match parse_per_level(&text) {
            Ok(v) => {
                self.per_level_error = None;
                if v != stored {
                    self.set_budget(on, v, cx);
                }
            }
            Err(e) => {
                self.per_level_error = Some(e);
                if blur {
                    let t = stored.to_string();
                    self.per_level.update(cx, |i, cx| i.set_value(t, window, cx));
                    self.per_level_error = None;
                }
            }
        }
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: config::Theme, cx: &mut Context<Self>) {
        let mode = match theme {
            config::Theme::Dark => ThemeMode::Dark,
            config::Theme::Light => ThemeMode::Light,
        };
        Theme::change(mode, None, cx);
        let accent = self.model.update(cx, |m, cx| {
            m.config.theme = theme;
            Shell::store_config(m);
            cx.notify();
            m.config.accent.clone()
        });
        apply_accent(accent.as_deref(), cx);
        cx.refresh_windows();
    }

    pub fn set_accent(&mut self, accent: Option<String>, cx: &mut Context<Self>) {
        let theme = self.model.update(cx, |m, _| {
            m.config.accent = accent;
            Shell::store_config(m);
            m.config.theme
        });
        // Re-apply the base theme so a cleared accent goes back to the default colour.
        self.set_theme(theme, cx);
    }

    pub fn rebuild_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (src, cache) = self.model.update(cx, |m, cx| {
            m.busy_names = true;
            if let Some(st) = m.state.as_mut() {
                st.status = "building names\u{2026}".into();
            }
            cx.notify();
            (
                sources(&m.args, &m.config),
                fefw_data::sources::default_cache_dir(),
            )
        });
        let task = cx.background_executor().spawn(async move {
            match src {
                Some(s) => Names::rebuild(&s, cache.as_deref()),
                None => Names::ids_only("no dump found"),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let names = task.await;
            this.update(cx, |this, cx| {
                this.model.update(cx, |m, cx| {
                    m.busy_names = false;
                    if let Some(st) = m.state.as_mut() {
                        st.set_names(names);
                        st.status = "Names rebuilt".into();
                    }
                    cx.notify();
                });
            })
            .ok();
        })
        .detach();
    }

    /// The slot picker: slots grouped by kind, the current one selected; a click switches
    /// and closes. Escape closes without switching.
    fn open_slot_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.clone();
        window.open_dialog(cx, move |dialog, window, cx| {
            let muted = cx.theme().muted_foreground;
            let mut list = v_flex()
                .gap_0p5()
                .max_h(rems(30.0))
                .overflow_y_scrollbar()
                .id("slot-list");
            if let Some(st) = model.read(cx).state.as_ref() {
                let mut group = String::new();
                for e in slot_entries(&st.session) {
                    if e.group != group {
                        group = e.group.clone();
                        list = list.child(
                            div()
                                .px_2()
                                .pt_3()
                                .pb_1()
                                .text_xs()
                                .font_medium()
                                .text_color(muted)
                                .child(group.clone()),
                        );
                    }
                    let m = model.clone();
                    let index = e.index;
                    let selected = st.slot == index;
                    list = list.child(
                        selectable_row(cx, ("slot", index), selected)
                            .child(div().flex_1().min_w_0().truncate().child(e.title.clone()))
                            .when(e.dirty, |r| {
                                r.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().warning)
                                        .child("\u{25cf} unsaved"),
                                )
                            })
                            .child(div().text_xs().text_color(muted).child(e.hint))
                            .on_click(move |_, window, cx| {
                                flush_wheel(window, cx);
                                m.update(cx, |m, cx| {
                                    if let Some(st) = m.state.as_mut() {
                                        st.slot = index;
                                    }
                                    cx.notify();
                                });
                                window.close_dialog(cx);
                            }),
                    );
                }
            }
            dialog
                .w(rems(30.0).to_pixels(window.rem_size()))
                .title(div().font_semibold().child("Open slot"))
                .child(list)
        });
    }

    /// Window chrome: app name and the slot picker on the leading side, the edit commands
    /// on the trailing side. The rest of the bar drags the window.
    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let mut bar = TitleBar::new().child(
            div()
                .pr_3()
                .text_sm()
                .font_semibold()
                .text_color(cx.theme().muted_foreground)
                .child("FEFW Save Editor"),
        );
        let Some(st) = m.state.as_ref() else {
            return bar;
        };
        let (title, dirty_slot) = slot_entries(&st.session)
            .into_iter()
            .find(|e| e.index == st.slot)
            .map_or_else(|| ("(no slot)".to_string(), false), |e| (e.title, e.dirty));
        let dirty = st.dirty_count();
        let (undo_len, redo_len) = (st.session.undo_len(), st.session.redo_len());
        // Controls in the bar sit in `occlude`d boxes: the kit marks the whole bar as the
        // window's drag area, and on Windows a press over it is a caption press (the OS
        // move loop eats the release, so a Button there never gets its click).
        bar = bar
            .child(
                div().occlude().child(Button::new("slot")
                    .small()
                    .outline()
                    .icon(IconName::HardDrive)
                    .label(if dirty_slot {
                        format!("{title} \u{25cf}")
                    } else {
                        title
                    })
                    .tooltip("Open another slot")
                    .on_click(cx.listener(|this, _, window, cx| this.open_slot_picker(window, cx)))),
            )
            .child(div().flex_1())
            .when(dirty > 0, |b| {
                b.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().warning)
                        .child(format!("\u{25cf} {dirty} unsaved")),
                )
            })
            .child(
                h_flex()
                    .occlude()
                    .gap_1()
                    .mr_2()
                    .child(
                        Button::new("undo")
                            .small()
                            .ghost()
                            .icon(IconName::Undo2)
                            .tooltip("Undo (Ctrl+Z)")
                            .disabled(undo_len == 0)
                            .on_click(cx.listener(|this, _, window, cx| this.undo_flushed(window, cx))),
                    )
                    .child(
                        Button::new("redo")
                            .small()
                            .ghost()
                            .icon(IconName::Redo2)
                            .tooltip("Redo (Ctrl+Y)")
                            .disabled(redo_len == 0)
                            .on_click(cx.listener(|this, _, window, cx| this.redo_flushed(window, cx))),
                    )
                    .child(
                        Button::new("save")
                            .small()
                            .primary()
                            .label("Save")
                            .tooltip("Save all changed slots (Ctrl+S)")
                            .disabled(dirty == 0)
                            .on_click(cx.listener(|this, _, window, cx| this.save_flushed(window, cx))),
                    ),
            );
        bar
    }

    /// A band under the title bar for conditions that affect the whole session.
    fn banner(&self, b: &Banner, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let (text, button) = match b {
            Banner::IdsOnly(why) => (
                format!("Names unavailable ({why}); showing ids only."),
                Some(
                    Button::new("pick-recomp")
                        .small()
                        .outline()
                        .label("Pick folder\u{2026}")
                        .tooltip("Pick the recomp folder (the one with fefw.ini)")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.pick_recomp_folder(window, cx)),
                        ),
                ),
            ),
            Banner::LoadErrors(v) => (
                format!(
                    "Could not read: {}",
                    v.iter()
                        .map(|(n, e)| format!("{n} ({e})"))
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
                None,
            ),
            Banner::ChangedOnDisk(n) => (
                format!("Changed on disk since you started editing: {}", n.join(", ")),
                None,
            ),
        };
        h_flex()
            .flex_none()
            .gap_3()
            .px_4()
            .py_2()
            .bg(cx.theme().warning.opacity(0.12))
            .border_b_1()
            .border_color(cx.theme().warning.opacity(0.4))
            .text_sm()
            .child(Icon::new(IconName::TriangleAlert).size_4().text_color(cx.theme().warning))
            .child(div().flex_1().min_w_0().child(text))
            .children(button)
            .into_any_element()
    }

    fn sidebar(&self, page: Page, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |p: Page, cx: &mut Context<Self>| {
            SidebarMenuItem::new(p.title())
                .id(p.title())
                .icon(p.icon())
                .active(p == page)
                .on_click(cx.listener(move |this, _, window, cx| this.set_page(p, window, cx)))
        };
        let data = [Page::Units, Page::Convoy, Page::Player, Page::Supports, Page::Flags];
        Sidebar::new("nav")
            .collapsible(SidebarCollapsible::None)
            .w(rems(11.0))
            .child(SidebarGroup::new("Save data").child(SidebarMenu::new().children(data.map(|p| item(p, cx)))))
            .child(SidebarGroup::new("Editor").child(SidebarMenu::new().child(item(Page::Settings, cx))))
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (left, unsaved, names) = self
            .model
            .read(cx)
            .state
            .as_ref()
            .map_or((String::new(), String::new(), String::new()), |s| {
                (
                    s.status.clone(),
                    unsaved_text(s.dirty_count()),
                    status_names(&s.names),
                )
            });
        h_flex()
            .flex_none()
            .gap_4()
            .px_4()
            .h_7()
            .border_t_1()
            .border_color(cx.theme().status_bar_border)
            .bg(cx.theme().status_bar)
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(div().flex_1().min_w_0().truncate().child(left))
            .when(!unsaved.is_empty(), |d| {
                d.child(div().text_color(cx.theme().warning).child(format!("\u{25cf} {unsaved}")))
            })
            .child(names)
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (page, loading, error, banner, has_state) = {
            let m = self.model.read(cx);
            (
                m.page,
                m.loading,
                m.error.clone(),
                m.state.as_ref().and_then(|s| s.banner.clone()),
                m.state.is_some(),
            )
        };

        let root = v_flex()
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, _: &Save, window, cx| this.save_flushed(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo_flushed(window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo_flushed(window, cx)))
            .on_action(cx.listener(|this, _: &Find, window, cx| {
                match this.model.read(cx).page {
                    Page::Flags => this.flags.update(cx, |v, cx| v.focus_search(window, cx)),
                    Page::Supports => this.supports.update(cx, |v, cx| v.focus_search(window, cx)),
                    Page::Units => this.units.update(cx, |v, cx| v.focus_search(window, cx)),
                    Page::Convoy => this.convoy.update(cx, |v, cx| v.focus_search(window, cx)),
                    _ => {}
                }
            }))
            .on_action(cx.listener(|this, _: &NextPage, window, cx| {
                let p = this.model.read(cx).page.next();
                this.set_page(p, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Reload, window, cx| this.reload(window, cx)))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.title_bar(cx));

        if !has_state {
            let body = match (&error, loading) {
                (Some(e), false) => empty_state(
                    cx,
                    IconName::FolderOpen,
                    "No save folder open",
                    e.clone(),
                )
                .child(
                    Button::new("pick-save")
                        .primary()
                        .label("Pick folder\u{2026}")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.pick(Pick::SaveFolder, window, cx)
                        })),
                ),
                _ => empty_state(
                    cx,
                    IconName::LoaderCircle,
                    "Loading saves\u{2026}",
                    "Reading the slots and building the name tables.",
                )
                .child(help_text(cx, "This takes a few seconds the first time.")),
            };
            return root.child(body);
        }

        let area = match page {
            Page::Settings => settings::view(self, cx).into_any_element(),
            Page::Units => self.units.clone().into_any_element(),
            Page::Convoy => self.convoy.clone().into_any_element(),
            Page::Player => self.player.clone().into_any_element(),
            Page::Supports => self.supports.clone().into_any_element(),
            Page::Flags => self.flags.clone().into_any_element(),
        };
        root.children(banner.map(|b| self.banner(&b, cx)))
            .child(
                h_flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(page, cx))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(area)),
            )
            .child(self.status_bar(cx))
    }
}
