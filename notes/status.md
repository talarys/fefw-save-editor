# Status

2026-12-22

## Decided
- Rust + gpui, user's choice over iced. Since 2026-12-22 through the single `gpui-kit` 1.1.0 dependency (gpui 0.3.0 + gpui-component 1.1.0).
- Version 1 = core pages: Units, Convoy, Player, Supports, Flags.
- Name tables built from the user's dump plus mods, not copied from the reference.

## Plan position
1. Study reference and saves: done.
2. Design doc: approved 2026-12-20.
3. Plans: plan 1 (save engine) approved. Plans 2 (name tables) and 3 (gpui app) follow.
4. Building plan 1 on branch `plan-1-save-engine`: tasks 1-5 done (container, checker, object tree, player, units).
   Tasks 6-8 (convoy, flags, supports) and the tree stack fix done 2026-12-22. Task 9 (session: undo,
   verification, backups, safe writes) done 2026-12-22. Whole-branch review fixes done 2026-12-22 (60 tests). Next: plan 2.
   Detailed ledger: `.superpowers/sdd/2026-12-20-plan-1-save-engine/progress.md` (git-ignored).
5. Plan 2 (name tables, `fefw-data`): plan written, awaiting review
   (`docs/superpowers/plans/2026-12-22-plan-2-name-tables.md`, 8 tasks). Branch `plan-2-name-tables`: tasks 1-8 done
   2026-12-22 (116 workspace tests); whole-branch review fixes (9 findings: test content strings, cache key LOGIC/version, inferred support flags, mod column checks, MSBT label cap, tmp cleanup, Sources::find(default_ini), flag-map proof, collision dedup) done 2026-12-22 (120 tests); next: plan 3 (gpui app).
   Ledger: `.superpowers/sdd/2026-12-22-plan-2-name-tables/progress.md`.
   Support point order (probe, 2026-12-22): the point-table pair hash is `fnv1_32("RID_<A>_RID_<B>")` over the
   Reliance characters (one order per pair in a save); every known hash of every oracle fixture matches, so
   `PointOrder::Derived`, not inferred. Open: no fixture save holds any `支援会話_` flag by the harvested names.
   Flag-name coverage of real saves is about 41% (hash proven; the rest are names found in no table).
6. Plan 3 (gpui app, `fefw-app`): plan 3 written, awaiting review
   (`docs/superpowers/plans/2026-12-22-plan-3-app.md`, 10 tasks, branch `plan-3-app`). Found while checking the pins:
   gpui 0.3.0 needs Rust 1.100.1 (gpui-macros uses `str::trim_prefix`); 1.100.1 installed side by side, the plan pins it
   in `rust-toolchain.toml`. The app starts via `gpui_platform::application()` (no `Application::new` in 0.3.0).
   Plan approved (current-HP editing deferred). Branch `plan-3-app`: tasks 1-4 done 2026-12-22 (config/discovery, app
   state/save flow, search, app shell + Settings; 141 workspace tests; edits measured at ~4 ms, so they stay on the UI thread). Tasks 5-6 (Units, Convoy) done 2026-12-22 (166 workspace tests); Tasks 7-9 (Player, Supports, Flags) done 2026-12-22 (181 workspace tests); task 10 (end-to-end test `tests/e2e.rs`, CLAUDE.md, notes) done 2026-12-22 (182 workspace tests). All three plans are built. Manual UI list: `notes/ui-checklist.md`. Ledger: `.superpowers/sdd/2026-12-22-plan-3-app/progress.md`.
7. Plan 4 (UI round 2: stat sliders, stat budget, grouped convoy): design approved
   (`docs/superpowers/specs/2026-12-22-ui-stat-sliders-convoy-groups-design.md`); plan 4 written, awaiting review
   (`docs/superpowers/plans/2026-12-22-plan-4-ui-round-2.md`, 8 tasks, branch `plan-4-ui-round-2`, not pushed).
   gpui-component 1.0.0 has a usable Slider (state from gpui-base 1.1.0; modified keys ignored, so Shift+arrow is ours).
   Our calls to confirm: Give all tops per-copy items up to N copies (never adds beyond, never removes); Reset to loaded
   is not checked against level/budget; groups start collapsed.
   Branch progress 2026-12-22: all 8 tasks built (stat rules, budget settings, Reset to loaded, convoy groups, group commands, Units sliders, grouped Convoy page, Settings switch + unsaved marker); 220 workspace tests. Awaiting the user's hand pass with the plan-4 sections of `notes/ui-checklist.md` (Units: stats, Convoy: groups, Settings: stat budget, Unsaved marker). Ledger: `.superpowers/sdd/2026-12-22-plan-4-ui-round-2/progress.md`.
8. UI remake on gpui-kit (branch `ui-gpui-kit`, not pushed), light process (UI only, no save changes):
   deps swap, shared widgets (`src/ui/widgets.rs`, usage notes at its top), shell + Settings, Units page as the
   reference page: done 2026-12-22 (220 workspace tests, clippy clean). Checked with the gpui-kit driver
   (`cargo build -p fefw-app --features driver`, `GPUI_KIT_DRIVER=stdin`, scratch APPDATA, fixtures/run); screenshots in
   `fixtures/shots/` (git-ignored). User likes the result. Next: Convoy (looks bad now), Player, Supports, Flags rebuilt
   on the same widgets (one worker per page, copying Units/Settings), then the user's hand pass.
   Round 2 (2026-12-22, user feedback): title-bar clicks fixed (root cause: the kit marks the whole bar as the
   Windows drag area, so presses on its buttons were caption presses; controls now in `occlude`d boxes, checked by
   `tools/titlebar-hittest.ps1`); level edit rebases the stored EXP in one undo step (save-writing change, model
   tests); Level+EXP on one row; mouse wheel on every number box (`widgets::wheel_number`, commit 450 ms after the
   last tick = one undo step); kit scrollbars everywhere (`scroll_area`, `list_scrollbar`, theme mode Always);
   Convoy rebuilt on the widgets (Collapsible group cards, inline quantity editor, kit Dialog with footer).
   Not run in the app (user asked for no UI testing): wheel stepping, Convoy page, scrollbars. One driver run hinted
   that after a wheel commit on a stat box the window did not redraw; unconfirmed, check by hand.
   Player, Supports, Flags rebuilt on the same widgets (2026-12-22, one commit each; cargo test and clippy clean, smoke run
   per page stayed up 6 s with empty stderr; one Player launch right after smoke-copy exited once, two reruns fine).
   Not run in the app (user asked for no UI testing): all three pages' layouts, segmented controls, wheel stepping and
   scroll bars on them. Flags keeps `uniform_list` (kit DataTable not used). Next: user's hand pass.

## Pending
- Remaining: whole-branch review of `plan-3-app`; the user's UI pass with `notes/ui-checklist.md`; try an edited slot in the game; push to the public repo (not pushed yet).
- Review plan 2. Spec still has two pre-revision lines about mods (Constraints "do not share one format", Calls made "CSV").
- Reference clone now at the session scratchpad; the oracle's default path in tools/oracle/run.ps1 is stale (pass -Reference; the reference sources sit at the repo root, not in src).

## Review follow-ups (plan 3, 2026-12-22)
- Opus review findings fixed (per-slot reload, convoy home-slot checks, duplicate person ids, ids-only health, settings rollback, inferred wording, e2e supports assert). See the plan 3 ledger.
- Deferred, measure in the user's hand test: Flags page rebuilds all rows on every model update; tasklist runs synchronously on Save; Supports page recomputes `find_table` per render.

## Review follow-ups (plan 1)
- Deferred: position-keyed edit addressing (units/flags addressed by payload position); fuzz tests for `Tree::read` and the edit paths.
- `fix_embedded_hashes` still scans the whole payload for the save magic (only the byte-for-byte read-back check guards it); restricting it to tree-known embedded saves needs the tree in `SlotFile::to_bytes`.
- Level edit now moves the raw EXP total with it (EXP in level kept), unlike the reference; one undo step (2026-12-22, user's call).
- `Session::edit_support` now takes the pair hash and the known-pairs set besides the offset.

## Wheel-commit review fixes (ui-gpui-kit)
- Pending wheel commits live in a registry (`widgets::Pending`, `flush_wheel`, `wheel_pending`). Undo, Redo, Save, page switch and slot switch flush (commit now) first, then run; shell does it deferred (`Shell::after_flush`) because commits may update the shell.
- `wheel_step` saturates and leaves values already outside the field's range untouched.
- Never run in the app (user tests by hand): Ctrl+Z / Save / page switch / slot switch within 450 ms of a wheel tick.

## Wheel only when focused (ui-gpui-kit)
- `widgets::wheel_number` now steps only while its box has keyboard focus (`InputState::focus_handle(cx).is_focused(window)`), decided by the pure `wheel_action`. Unfocused box: wheel passes through, page scrolls. Focused box: steps and stops propagation (no page scroll). Commit/flush behaviour unchanged.
- Never run in the app (user tests by hand): focus detection on the real input, page scroll over an unfocused box.
