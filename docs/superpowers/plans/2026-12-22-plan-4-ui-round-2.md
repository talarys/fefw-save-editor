# Plan 4: UI Round 2 (stat sliders, stat budget, grouped convoy) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Stats edited with sliders capped at the unit's level, an optional stat budget (level × points per level, set in Settings), and a convoy shown as collapsible item-type groups with per-group "Set quantity…" and "Set quantity of all…" (UI wording; the model function is `give_all`).

**Architecture:** All rules are pure functions in `crates/fefw-app/src/model` with unit tests: a new `model/stats.rs` (budget, points, slider range, `can_set`, clamping), the stat command and reset baseline in `model/units.rs` + `model/state.rs`, grouping and group commands in `model/convoy.rs`. Views in `src/ui` only draw and call those functions; each view task ends with a smoke run and a section in `notes/ui-checklist.md` for the user's hand test.

**Tech Stack:** unchanged from plan 3: Rust 1.100.1, `gpui =0.3.0`, `gpui_platform =0.3.0`, `gpui-component =1.0.0` (pulls `gpui-base 1.1.0`, pinned by `Cargo.lock`), `serde`, `serde_json`; dev `tempfile`. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-22-ui-stat-sliders-convoy-groups-design.md`

### Checked before writing (2026-12-22)

- **gpui-component 1.0.0 has a usable slider** (`gpui_component::slider::{Slider, SliderState, SliderEvent}`, state re-exported from `gpui-base 1.1.0`). `SliderState::new().min(f32).max(f32).step(1.0).default_value(f32)`; `set_value`, `set_min`, `set_max` (emit no event); `value() -> SliderValue` (`.start()` / `.end()` give the `f32`). Events: `SliderEvent::Change(SliderValue)` while dragging, `SliderEvent::Release(SliderValue)` once on release **and after every keyboard step**. Element: `Slider::new(&state).horizontal().disabled(bool)`. Built-in keys: Left/Right/Up/Down = one step, PageUp/PageDown = 10 steps, Home/End = ends; **any key with a modifier is ignored** (`key_delta` returns `None`), so Shift+arrow = 5 is ours to add. No custom slider view is needed.
- `fefw_save::session::Session::edit(slot, label, f: FnOnce(&Payload) -> Result<(Vec<u8>, Expect)>)` is public and records one undo step; `Check::Text { what, read, want }` is public. `units::apply(&Payload, unit_start, UnitEdit) -> Result<Vec<u8>>` does not range-check (only `Session::edit_unit` does), and for `Stat(0, v)` moves max HP by the same difference. `Payload` is `fefw_save::blocks::Payload` with `Payload::parse(Vec<u8>)`.
- `STAT_NAMES` order is `HP, Str, Mag, Dex, Spd, Lck, Def, Res, Cha` (indices 0-8). The user's layout pairs are therefore `(1,2) Str/Mag, (3,4) Dex/Spd, (6,7) Def/Res, (8,5) Cha/Lck`, HP (0) alone on top.
- `Config` is held by `AppModel` (UI), not `AppState`; `#[serde(default)]` is on the struct, so missing keys take `Config::default()`. `AppState::new(Loaded)` is called in many tests, so the budget field on `AppState` gets a default and the shell copies the config into it.
- The top bar (slot button, "● N unsaved", Undo/Redo/Save) is already on every page; the slot button does not show whether *this* slot is dirty.

## Global Constraints

- **The repo is public.** No dump data, item names, mod names or message text in tracked files, tests, comments or commit messages. Kind labels are generic English words written by us; tests use synthetic `Names`.
- No change to the save engine (`crates/fefw-save`): its 0–255 stat check and every rule stay. The budget is an editor preference.
- Budget applies only to the 9 stat gains ("Points = the sum of the 9 stat gains shown in the editor, HP included"). Not to level, EXP, skills, items.
- Nothing is changed on load, on save, on a level change or when the budget is switched on: a unit over budget or above level "is left as it is". Only an explicit user edit writes.
- Out-of-range input is refused with a message, never clamped into a write. (Clamping a slider *thumb* while dragging is display only; the write still goes through `can_set`.)
- One user action = one undo step: one slider release, one typed commit, one Reset, one group Set quantity, one Give all.
- "Budget = unit level × a number in Settings; default 5; switch off by default." Points per level: 1–50.
- Quantity maximum stays `STACK_MAX = 999`; an over-maximum request is refused, not clamped.
- The home-slot and materials rules stay marked as inferred in the UI.
- `settings.json`: new keys default so old files still load.
- UI is tested by the user by hand: each view task does one smoke launch (no screenshot or click driving) and adds a section to `notes/ui-checklist.md`.
- Nothing panics on bad input: no `unwrap` in non-test code outside `main`. `cargo clippy --workspace -- -D warnings` clean after every task.

## Review Focus

1. **A stored value the slider "cannot" hold** (gain above the level after a level drop or an old editor, or a negative gain): the slider must show the real value, nothing is written on display, the same value again records no step, lowering (above level) or raising (negative) works, the other direction is refused. Tests in Task 1 (`clamp_matches_can_set`, `above_level_and_negative`) and Task 2 (`level_drop_leaves_stats`, `same_value_no_step_even_when_over`).
2. **Old or hand-edited `settings.json`** (no budget keys, `points_per_level` 0, 999 or a string): loads with defaults / the value clamped into 1–50, never fails to load. Test in Task 2 (`old_settings_load_with_budget_defaults`).
3. **Give all into a nearly full convoy:** each per-copy item gets all its copies or none; refused items are counted by reason; the preview equals what Apply does; a refused-everything run records no undo step. Tests in Task 5 (`give_all_no_room_counts_per_item`, `preview_equals_apply`).
4. **Reset after a save or a reload:** the baseline is the last save/load of that slot, not app start, and a reset never touches level, class or items. Tests in Task 3 (`baseline_moves_on_save`, `reset_keeps_other_fields`).
5. **Search while groups are collapsed:** matching rows show with their groups opened; clearing the search brings back the remembered collapsed state; a group with no rows in the convoy still has a header (so Give all is reachable). Test in Task 4 (`lines_search_opens_groups`).

---

### Task 1: Stat rules (`model/stats.rs`)

**Files:**
- Create: `crates/fefw-app/src/model/stats.rs`
- Modify: `crates/fefw-app/src/model/mod.rs` (add `pub mod stats;`)
- Test: `crates/fefw-app/tests/stats.rs` (synthetic arrays only, no fixtures)

**Interfaces:**
- Produces (all `pub` in `model::stats`):
  - `PER_LEVEL_MIN: u16 = 1`, `PER_LEVEL_MAX: u16 = 50`, `PER_LEVEL_DEFAULT: u16 = 5`
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] struct Budget { on: bool, per_level: u16 }`, `Default` = `{ on: false, per_level: 5 }`; `Budget::limit(&self, level: u8) -> Option<u32>` (`None` when off, else `budget(level, per_level)`)
  - `budget(level: u8, per_level: u16) -> u32` = `level * per_level`
  - `points(stats: &[i16; 9]) -> i32` = plain sum (negatives count as negative)
  - `slider_max(level: u8) -> i16` = `level`
  - `slider_range(level: u8, stored: i16) -> (i16, i16)` = `(min(0, stored), max(level, stored))` (the track extends to a stored value outside 0..=level)
  - `max_allowed(stats: &[i16; 9], index: usize, level: u8, budget: Option<u32>) -> i16` = `max(old, min(level, old + max(0, remaining)))`, `remaining = budget - points` (no budget → `level`)
  - `clamp_stat(stats: &[i16; 9], index: usize, new: i32, level: u8, budget: Option<u32>) -> i16`: nearest accepted value: `new == old` → old; `new < 0` → `old` if `old < 0`, else `0`; otherwise `min(new, max_allowed)`, but `old` when `max_allowed < 0`
  - `can_set(stats: &[i16; 9], index: usize, new: i32, level: u8, budget: Option<u32>) -> Result<(), String>`: `Ok` exactly when `clamp_stat(..) == new`; errors (exact text, `{name}` from `units::STAT_NAMES`):
    - index ≥ 9: `No such stat`
    - `new < 0`: `{name} cannot go below 0`
    - raise above level: `{name} can go up to the unit's level ({level})`
    - raise while `points > budget`: `This unit is over its stat budget ({points} / {budget}); lower a stat first`
    - raise past the budget: `Only {left} stat point(s) left of {budget}`
  - `max_allowed` and `clamp_stat` with `index >= 9` return `0` without panicking (callers go through `can_set`, which refuses first).
  - `points_line(points: i32, level: u8, b: Budget) -> (String, bool)`: on → `("Points {points} / {budget}   (level {level} × {per_level})", points > budget)`; off → `("Points {points}", false)`

- [ ] **Step 1: Write the failing tests** in `tests/stats.rs`:
  - `budget_and_points`: `budget(10, 5) == 50`; `budget(99, 50) == 4950`; `points(&[5,5,0,4,5,2,4,3,0]) == 28`; with a `-3` entry the sum drops by 3; `Budget::default() == Budget { on: false, per_level: 5 }`; `Budget::default().limit(10) == None`; `Budget { on: true, per_level: 5 }.limit(10) == Some(50)`.
  - `slider_range_extends`: `slider_range(10, 4) == (0, 10)`; `slider_range(10, 15) == (0, 15)`; `slider_range(10, -2) == (-2, 10)`; `slider_max(7) == 7`.
  - `budget_off_caps_at_level`: stats all 0, level 10, `None`: `can_set(.., 1, 10, ..)` ok, `11` → error containing `up to the unit's level (10)`, `-1` → `cannot go below 0`, index 9 → `No such stat`.
  - `budget_on_stops_at_budget`: level 10, budget `Some(50)`, stats summing to 48 with Str = 5: raise Str to 7 ok, to 8 → `Only 2 stat point(s) left of 50`; `max_allowed(.., 1, 10, Some(50)) == 7`.
  - `over_budget_lowering_only`: points 52, budget 50, Str = 6: Str → 5 ok; Str → 7 → `over its stat budget (52 / 50)`; Str → 6 (same) ok; `max_allowed == 6`.
  - `above_level_and_negative`: level 10, Str = 15: 14 ok, 16 refused, 15 ok; `max_allowed == 15`. Str = -3: -3 ok (same), 0 and 4 ok (raise), -4 and -1 refused (`cannot go below 0`); `clamp_stat(.., -1, ..) == -3`.
  - `clamp_matches_can_set`: for levels `{1, 10, 99}`, budgets `{None, Some(0), Some(10), Some(50)}`, old values `{-3, 0, 5, 12, 120}` in Str with other stats `[3; 9]`, and every `new` in `-5..=130`: `can_set(..).is_ok() == (clamp_stat(..) == new as i16)`, and every `clamp_stat` result passes `can_set`.
  - `points_line_text`: on, 38 points, level 10 × 5 → `("Points 38 / 50   (level 10 × 5)", false)`; 52 points → second value `true`; off → `("Points 38", false)`.
- [ ] **Step 2: Run** `cargo test -p fefw-app --test stats` → FAIL (module missing).
- [ ] **Step 3: Implement** `model/stats.rs` with the signatures above (compute in `i32`, cast to `i16` only after clamping).
- [ ] **Step 4: Run** → PASS; clippy clean.
- [ ] **Step 5: Commit** `crates/fefw-app/src/model/stats.rs crates/fefw-app/src/model/mod.rs crates/fefw-app/tests/stats.rs` with message `Add stat budget and slider rules`.

### Task 2: Budget settings and the checked stat command

**Files:**
- Modify: `crates/fefw-app/src/model/stats.rs` (`parse_per_level`), `crates/fefw-app/src/model/config.rs` (struct `Config`, lines 16-24), `crates/fefw-app/src/model/state.rs` (`AppState`, `AppState::new`), `crates/fefw-app/src/model/units.rs` (`UnitDetail`, `unit_detail`, `set_stat` lines 206-226), `crates/fefw-app/src/ui/units.rs:169` (caller only: `m::set_stat(st, slot, person, i - STAT0, m::parse_stat(&text)?)` style), `crates/fefw-app/src/ui/shell.rs` (`loaded`: copy budget into the new state)
- Test: `crates/fefw-app/tests/config.rs` (add `..Config::default()` to the literal in `config_round_trip` or set the new fields), `crates/fefw-app/tests/units.rs`

**Interfaces:**
- Consumes: Task 1 (`Budget`, `can_set`, `points`, `PER_LEVEL_*`).
- Produces:
  - `Config` gains `pub stat_budget: bool` (default `false`) and `pub points_per_level: u16` (default `5`); `Default` becomes a manual impl (derive would give 0). A non-number `points_per_level` in the file must not reset the whole file: use `#[serde(default, deserialize_with = …)]` on that field that falls back to 5, or document that a bad value resets to defaults (the test pins which).
  - `Config::budget(&self) -> Budget`: `per_level` clamped into `1..=50`.
  - `model::stats::parse_per_level(text: &str) -> Result<u16, String>`: `Points per level must be a whole number from 1 to 50`.
  - `AppState` gains `pub budget: Budget` (`Budget::default()` in `AppState::new`). The shell sets `st.budget = m.config.budget()` right after `AppState::new(l)` in `Shell::loaded`.
  - `model::units::parse_stat(text: &str) -> Result<i32, String>`: trimmed `i32`, else `Stats must be whole numbers`.
  - **Signature change:** `model::units::set_stat(st: &mut AppState, slot: usize, person: u32, index: usize, value: i32) -> Result<(), String>`; checks `can_set(&u.stats, index, value, u.level, st.budget.limit(u.level))` inside the `run` closure (so slider, typed field and nudge all pass it), keeps the max-HP `1..=HP_MAX` check, then `UnitEdit::Stat(index, value as i16)`.
  - `UnitDetail` gains `pub points: i32`, `pub budget: Option<u32>` (from `st.budget.limit(level)`).

- [ ] **Step 1: Write the failing tests.**
  - `tests/config.rs::old_settings_load_with_budget_defaults`: a `settings.json` holding only `{"theme":"Light"}` → `theme == Light`, `stat_budget == false`, `points_per_level == 5`; `{"points_per_level":0}` → `budget().per_level == 1`; `999` → `50`; round trip of `stat_budget: true, points_per_level: 12` keeps both; `parse_per_level` accepts `"1"`, `"50"`, refuses `"0"`, `"51"`, `"x"`, `""`.
  - `tests/units.rs` (fixtures; skip without), update `inline_refusals` to the new signature (`set_stat(.., 1, 256)`, `-1`, index 9) plus `parse_stat("abc").is_err()`; rewrite `hp_overflow_refused` to set HP to the unit's level and check max HP moves by `level - old`.
  - `budget_off_level_cap`: a unit with Str ≤ level - 1: Str = level ok; Str = level + 1 refused, `undo_len` unchanged.
  - `budget_on_refuses_raise_allows_lower`: `st.budget = Budget { on: true, per_level: 1 }`; pick a unit with `points > level` and a stat ≥ 1 (else print skip): raising a stat below level → `Err` containing `over its stat budget`, no step; lowering a positive stat by 1 → `Ok`, one step. With `per_level: 50` the same raise is `Ok`.
  - `same_value_no_step_even_when_over`: budget on, `per_level: 1`, any unit: `set_stat` with each stat's own value → `Ok`, `undo_len` unchanged.
  - `level_drop_leaves_stats`: a unit with some stat `s ≥ 2` and level > 1: `set_level` to `s - 1` (≥ 1) → stats unchanged; `unit_detail` still shows `s`; raising that stat is refused, lowering it is ok.
  - `detail_has_points_and_budget`: `unit_detail(..).points == points(&stats)`; `budget == None` by default, `Some(level * 5)` with `Budget { on: true, per_level: 5 }`.
- [ ] **Step 2: Run** `cargo test -p fefw-app --test config --test units` → FAIL (compile errors on the new names).
- [ ] **Step 3: Implement** the config fields, `Config::budget`, `parse_per_level`, `AppState::budget`, `parse_stat`, the new `set_stat`, the `UnitDetail` fields, the one-line caller change in `ui/units.rs` and the shell line in `loaded`.
- [ ] **Step 4: Run** `cargo test --workspace` → PASS; clippy clean.
- [ ] **Step 5: Commit** with message `Check stat edits against level and budget; budget settings`.

### Task 3: Reset to loaded (per-slot stat baseline)

**Files:**
- Modify: `crates/fefw-app/src/model/state.rs`, `crates/fefw-app/src/model/units.rs`
- Test: `crates/fefw-app/tests/units.rs`

**Interfaces:**
- Consumes: `Session::edit`, `Check::Text`, `units::{list, apply}`, `blocks::Payload::parse`, `find_unit`, `READ_ONLY`, `HP_MAX`.
- Produces:
  - `AppState` gains a private `stat_baseline: Vec<BTreeMap<u32, [i16; 9]>>` (index = slot; first unit wins for a repeated person id) and `pub fn refresh_baselines(&mut self)`: re-captures every slot that is **not dirty**. Called at the end of `AppState::new`, after a successful `save` (`SaveOutcome::Saved`), in `reload_all`, `reload_changed` and `on_focus`.
  - `AppState::baseline_stats(&self, slot: usize, person: u32) -> Option<[i16; 9]>`
  - `UnitDetail` gains `pub baseline: Option<[i16; 9]>` (the view enables Reset when `Some(b) && b != stats && !read_only`).
  - `model::units::reset_stats(st: &mut AppState, slot: usize, person: u32) -> Result<(), String>`: refuses withdrawn/duplicate like `run`; no baseline → `No loaded values for this unit`; equal → `Ok` with no step; else **one** `st.session.edit(slot, "Reset stats", …)` that applies `UnitEdit::Stat(i, b[i])` for each differing `i` through `units::apply`, re-parsing with `Payload::parse` between stats, with one `Check::Text { what: "stats", read: <the unit's stats as {:?}>, want: format!("{b:?}") }` and the max-HP `1..=HP_MAX` check on the result; `st.apply(r, "Reset stats to loaded")`. Not checked against level or budget: it restores values that were in the file (see the spec note in the report).

- [ ] **Step 1: Write the failing tests** (fixtures; skip without):
  - `reset_restores_loaded_stats_in_one_step`: change two stats of one unit with `set_stat` (values ≤ level), note `undo_len` = n; `reset_stats` → stats equal the loaded ones, `undo_len == n + 1`; `st.undo()` → the two edited values are back.
  - `reset_keeps_other_fields`: change level and one stat, reset → stat restored, level stays the new one; max HP equals the loaded max HP when HP was the changed stat.
  - `reset_no_change_no_step`: untouched unit → `Ok`, no step.
  - `baseline_moves_on_save`: edit Str, `st.save(false)` → `Saved`; edit Str again; reset → Str is the saved value, not the first-loaded one.
  - `baseline_survives_other_slot_edits`: edit slot A's unit, reload_changed / on_focus with no disk change → A's baseline is still the loaded value (A is dirty, so not re-captured).
  - `reset_withdrawn_refused`: a withdrawn unit (skip if none) → `Err(READ_ONLY)`.
- [ ] **Step 2: Run** `cargo test -p fefw-app --test units` → FAIL.
- [ ] **Step 3: Implement** the baseline, `refresh_baselines` calls, `baseline_stats`, `UnitDetail::baseline`, `reset_stats`.
- [ ] **Step 4: Run** `cargo test --workspace` → PASS; clippy clean.
- [ ] **Step 5: Commit** with message `Add Reset to loaded for unit stats`.

### Task 4: Convoy groups by item type

**Files:**
- Modify: `crates/fefw-app/src/model/convoy.rs` (`ConvoyRow`, `view`, new items below)
- Test: `crates/fefw-app/tests/convoy.rs` (extend `synth()`: add 2 items of kind 4 per-copy and 1 stacking item of kind 9, so three kinds plus Materials exist)

**Interfaces:**
- Consumes: `materials(n)`, `Names::{all, item_info}`, `model::search::Query`.
- Produces:
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)] enum GroupKey { Kind(u8), Materials, Unknown }` (derive order = display order: kinds ascending, then Materials, then Unknown).
  - `KIND_LABELS: &[(u8, &str)]`: generic plural English words written by us (e.g. `Swords`, `Lances`, `Axes`, `Bows`, `Tomes`, `Staves`, `Shields`, `Consumables`); see Step 3 for how the numbers are chosen.
  - `group_label(key: GroupKey) -> String`: `Materials`, `Unknown type`, a `KIND_LABELS` hit, else `Type {k}`.
  - `group_of(n: &Names, mats: &HashSet<u32>, id: u32) -> GroupKey`: in `mats` → `Materials`; `item_info` → `Kind(kind)`; else `Unknown`.
  - `ConvoyRow` gains `pub group: GroupKey` (filled in `view`, `materials(n)` collected once per call).
  - `all_groups(n: &Names) -> Vec<GroupKey>`: every group of every item in the names, sorted, deduplicated (empty without tables).
  - `group_items(n: &Names, key: GroupKey) -> Vec<u32>`: every item id of that group (mod items included), in item-table `row` order.
  - `enum Line { Header { key: GroupKey, label: String, count: usize, open: bool }, Row(ConvoyRow) }` (derive `Debug, Clone, PartialEq`).
  - `lines(groups: &[GroupKey], rows: &[ConvoyRow], q: &Query, collapsed: &HashSet<GroupKey>) -> Vec<Line>`: one header per group in `groups ∪ groups of rows` (sorted); `count` = rows of that group matching `q`; empty query → every header, rows only under open groups (`!collapsed.contains`), `open` reflects that; non-empty query → only groups with a match, all `open: true`, only matching rows (same match rule as the page today: every word in `search_text` or the hex id).

- [ ] **Step 1: Write the failing tests:**
  - `rows_carry_their_group`: on the extended `synth()` names, a convoy with one gear item, one kind-9 stack and one material → `view` rows have `Kind(1)`, `Kind(9)`, `Materials`; ids-only names → every row `Unknown`.
  - `labels_generic_and_fallback`: `group_label(Kind(200)) == "Type 200"`, `group_label(Materials) == "Materials"`; every `KIND_LABELS` label is ASCII and unique, every kind number unique.
  - `group_items_in_row_order`: `group_items(&n, Materials)` equals `materials(&n)`; `group_items(&n, Kind(4))` has the two kind-4 ids by row; `all_groups` = `[Kind(1), Kind(4), Kind(9), Materials]`.
  - `lines_collapse_and_counts`: collapsed = `{Materials}` → Materials header `open: false` with its count and no Materials rows; other groups list their rows; a group with no rows (`Kind(4)`) still has a header with `count: 0`.
  - `lines_search_opens_groups`: query matching one material key while Materials is collapsed → only the Materials header (`open: true`) and that row; empty query again → collapsed state honoured.
- [ ] **Step 2: Run** `cargo test -p fefw-app --test convoy` → FAIL.
- [ ] **Step 3: Choose the kind numbers for `KIND_LABELS`.** With the dump present, run a throwaway local probe (an `#[ignore]` test or scratch binary **not committed**) that prints, per `ItemInfo::kind`: item count, share of `own_slot`, and 3 sample English names. Map only kinds whose samples clearly share one generic type to a generic word; everything else stays `Type <n>`. Record the mapping reasoning (numbers and generic words only, no names) in the commit message body.
- [ ] **Step 4: Implement** the items above.
- [ ] **Step 5: Run** → PASS (whole workspace); clippy clean.
- [ ] **Step 6: Commit** with message `Group convoy rows by item type`.

### Task 5: Group commands (Set quantity, Give all)

**Files:**
- Modify: `crates/fefw-app/src/model/convoy.rs` (replace `MaterialsReport` / `all_materials` lines 345-396)
- Test: `crates/fefw-app/tests/convoy.rs` (port `all_materials_synthetic`, the `all_materials` part of `stack_in_pool_or_wrong_slot_is_not_counted`, and `materials_count_from_dump` to `give_all(.., &group_items(&n, GroupKey::Materials), ..)` with the same counts; `ids_only_refuses_add_allows_qty` checks `give_all` instead)

**Interfaces:**
- Consumes: Task 4 (`GroupKey`, `group_of`, `group_items`), `stack_slot`, `home_slot`, `is_empty`, `plain`, `GEAR_POOL_END`, `STACK_MAX`.
- Produces:
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)] struct GroupSetReport { set: usize, skipped: usize }`
  - `set_group_qty(c: &Convoy, n: &Names, key: GroupKey, qty: u16) -> Result<(Convoy, GroupSetReport), String>`: `qty` in `1..=STACK_MAX` else `Quantity must be from 1 to 999`; needs tables (`Needs the name tables to know how this item is stored`); every non-empty slot whose item is in `key`: forged copy (`extra.is_some()`) or `own_slot` → `skipped`, else qty set → `set`.
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)] struct GiveReport { set: usize, added_stacks: usize, added_copies: usize, copies_needed: usize, pool_free: usize, no_room: usize, no_home: usize, blocked: usize }` (`no_room`, `no_home`, `blocked` count items; `pool_free` = empty slots below `GEAR_POOL_END` before the run). `GiveReport::refused(&self) -> usize` = the three summed.
  - `give_all(c: &Convoy, n: &Names, ids: &[u32], qty: u16) -> Result<(Convoy, GiveReport), String>`: same `qty` and tables checks; for each id in order:
    - stacking: existing stack (`stack_slot` `Ok(Some(k))`) → set to `qty` (`set`); `stack_slot` `Err` → `blocked`; absent → `home_slot` `Err` → `no_home` (does **not** abort the run, unlike today's `all_materials`); home slot occupied → `blocked`; else placed (`added_stacks`).
    - per-copy: topped up to `qty` plain copies (existing plain copies of the id anywhere count; forged copies do not; never removes); `need` adds to `copies_needed`; all `need` copies go into the lowest free pool slots or none (`no_room`).
    - Home slots are learned from the input convoy `c` (as today).
  - The dialog's preview is `give_all` on the current convoy without applying; Apply calls it again inside `apply_convoy`.

- [ ] **Step 1: Write the failing tests** (synthetic):
  - `set_group_qty_skips_per_copy_and_forged`: convoy with two kind-9 stacks, two kind-1 gear copies and one forged kind-9 copy (an `Item` with `extra: Some(..)` in the pool) → `set_group_qty(.., Kind(9), 7)` sets both stacks to 7, report `{ set: 2, skipped: 1 }`; `Kind(1)` → `{ set: 0, skipped: 2 }` and the convoy unchanged; `0` and `1000` → `Err`; ids-only → `Err`.
  - `give_all_materials_matches_old_counts`: on `with_stacks()`, `give_all(.., &group_items(&n, Materials), 5)` → `(set, added_stacks, blocked) == (7, 3, 0)` and every material at 5 in its home slot.
  - `give_all_per_copy_tops_up`: one copy of gear id 100 present, `give_all(.., &[100, 101, 102], 3)` → 100 gets 2 more, 101 and 102 get 3 each, `added_copies == 8`, `copies_needed == 8`; running it again adds nothing.
  - `give_all_no_room_counts_per_item`: a 60-slot convoy with 4 free pool slots, `give_all(.., &[100, 101], 3)` → 100 gets 3 copies, 101 gets none, `no_room == 1`, `copies_needed == 6`, `pool_free == 4`.
  - `give_all_unknown_home_is_counted_not_fatal`: a convoy with one stack only (too few neighbours) → every absent stacking id lands in `no_home`, the call is `Ok`.
  - `preview_equals_apply`: through `apply_convoy` on a fixture state with dump names (skip without): the report from a dry `give_all` on the read convoy equals the one from the applied call; if `added_stacks + added_copies + set == 0` changes nothing, `undo_len` unchanged.
- [ ] **Step 2: Run** `cargo test -p fefw-app --test convoy` → FAIL.
- [ ] **Step 3: Implement** `GroupSetReport`, `set_group_qty`, `GiveReport`, `give_all`; delete `MaterialsReport` and `all_materials`; fix `ui/convoy.rs` `open_materials` to call `give_all(c, &names, &group_items(&names, GroupKey::Materials), q)` so the crate builds (Task 7 replaces the dialog).
- [ ] **Step 4: Run** `cargo test --workspace` → PASS; clippy clean.
- [ ] **Step 5: Commit** with message `Add group Set quantity and Give all to the convoy model`.

### Task 6: Units page: sliders, points line, Reset, keyboard

**Files:**
- Modify: `crates/fefw-app/src/ui/units.rs`, `notes/ui-checklist.md` (Units section)
- Test: none (view); smoke run

**Interfaces:**
- Consumes: `UnitDetail { stats, level, points, budget, baseline, read_only }`, `model::stats::{slider_range, max_allowed, clamp_stat, points_line, Budget}`, `units::{set_stat, parse_stat, reset_stats, STAT_NAMES}`, `AppState::budget`, `gpui_component::slider::{Slider, SliderState, SliderEvent}`.
- Layout constant in the view: `const STAT_ROWS: [&[usize]; 5] = [&[0], &[1, 2], &[3, 4], &[6, 7], &[8, 5]];` (HP full width, then Str/Mag, Dex/Spd, Def/Res, Cha/Lck, each pair half width).

- [ ] **Step 1: Slider per stat.** Keep the 9 stat `Field`s (typed value, same commit-on-Enter/blur flow, now via `parse_stat` + `set_stat`) and add `sliders: Vec<Entity<SliderState>>` (9, `step(1.0)`). In `sync`, for the shown unit set each slider's range from `slider_range(level, stored)` (call `set_max` before `set_min`) and its value to the stored value; disabled when `read_only`.
- [ ] **Step 2: Slider events.** `SliderEvent::Change(v)`: `c = clamp_stat(stats, i, v.start().round() as i32, level, budget)`; if `c != v` put the thumb back with `set_value(c)`; show `c` in the stat's field text (display only). `SliderEvent::Release(v)`: commit `set_stat(st, slot, person, i, clamped)` (one undo step per release; a keyboard step also ends in a Release, so each key press is one step). On `Err` show it inline under that stat and resync the thumb to the stored value.
- [ ] **Step 3: Shift+arrow nudge.** Wrap each slider in a `div` with `on_key_down`: when `keystroke.modifiers.shift` and key is `left`/`down` (−5) or `right`/`up` (+5), commit `clamp_stat(stats, i, stored ± 5, ..)` via `set_stat` when it differs from stored, and `cx.stop_propagation()`. Plain arrows are the slider's own (±1). If the slider's focus handle swallows the event before the wrapper sees it, use a `key_context("StatSlider")` + `KeyBinding::new("shift-right", NudgeUp, Some("StatSlider"))` action pair in `ui/actions.rs` instead.
- [ ] **Step 4: Rows and markers.** Render `STAT_ROWS`: label (56 px), slider (flex), value field (60 px). A stored value above the level shows a small `above level` tag in `theme.warning`; a negative one `below 0 (stored)`. Header line above the grid: `Stats` on the left, `points_line(d.points, d.level, st.budget).0` on the right, in `theme.danger` when the second value is true, muted otherwise (pinned: it is part of the detail header, outside the tab area). `Reset to loaded` button at the right of the last row, disabled unless `baseline` differs from `stats` and not `read_only`, calling `act(|st, s, p| m::reset_stats(st, s, p))`. Keep the existing "Stats are gains…" note.
- [ ] **Step 5: Build and smoke.** `cargo build -p fefw-app`; `pwsh tools/smoke-copy.ps1`; launch `target/debug/fefw-save-editor --dir fixtures/run` for ~6 s with `FEFW_START_PAGE=Units`, check it starts without a panic in stderr, stop it by its pid.
- [ ] **Step 6: Checklist.** Replace Units items 4 and the stat part of the grid in `notes/ui-checklist.md` with a "Units: stats (plan 4)" block: slider max = level; HP row full width, the four pairs as laid out; drag stops at level; typed value above level → red message; arrow keys ±1, Shift+arrow ±5, Home/End; one undo step per release/key; a unit with a stat above its level (lower the level to make one) shows the full value with "above level", can be lowered, not raised; Reset to loaded restores the 9 stats in one undo step and leaves level alone, is greyed when nothing changed; points line shows `Points N` with the budget off.
- [ ] **Step 7: Commit** `crates/fefw-app/src/ui notes/ui-checklist.md` with message `Units: stat sliders, points line, Reset to loaded`.

### Task 7: Convoy page: groups, Set quantity…, Give all…

**Files:**
- Modify: `crates/fefw-app/src/ui/convoy.rs`, `notes/ui-checklist.md` (Convoy section)
- Test: none (view); smoke run

**Interfaces:**
- Consumes: Task 4 (`GroupKey`, `Line`, `lines`, `all_groups`, `group_label`, `group_items`), Task 5 (`set_group_qty`, `give_all`, `GiveReport`, `GroupSetReport`), `apply_convoy`, `view`, `Health`.

- [ ] **Step 1: Grouped list.** `ConvoyView` gains `collapsed: HashSet<GroupKey>` (session-only; starts with every group collapsed the first time a slot's view is built, then only the user's clicks change it). The `uniform_list` renders `lines(&all_groups(names), &rows, &q, &self.collapsed)`: a `Line::Row` as today; a `Line::Header` as a 28 px row: `▸`/`▾`, `{label} ({count})`, then `Set qty…` (stacks already present) and `Set quantity of all…` (tops up) buttons on the right; clicking the header text toggles `collapsed` (ignored while a search is active). Row selection, the quantity field, Set and Remove stay as they are.
- [ ] **Step 2: Set quantity dialog.** Title `Set quantity: {label}`; text `Sets every stacking item of this type already in the convoy. Per-copy items and forged copies are skipped.`; quantity input (default `"1"`), Apply → `apply_convoy(st, slot, |c| set_group_qty(c, &names, key, q).map(|(d, r)| { rep = Some(r); d }))`, status `{label}: {set} set, {skipped} skipped (per-copy or forged)`; errors inline in the dialog; Cancel changes nothing. Disabled when the convoy is not editable or ids-only.
- [ ] **Step 3: Set quantity of all dialog.** Title `Set quantity: {label}`; text `Set quantity of each to N. Stacks are set to N (added when absent); per-copy items are topped up to N copies, never beyond, never removed.`; the inferred badge line `Where items go is inferred from saves.`; quantity input (default `"1"`); a preview line recomputed from the input on every dialog render via a dry `give_all` on the current convoy: `Sets {set}, adds {added_stacks} stacks and {added_copies} copies. Copies need {copies_needed} free slots; {pool_free} are free.`, and when `refused() > 0` a warning line `{refused} item(s) would be refused: {no_room} no free slot, {no_home} slot unknown, {blocked} slot taken.` (invalid quantity → the parse error instead). Apply → `give_all` inside `apply_convoy`, status `{label}: {n} items set to {N} ({set} stacks set, {added_stacks} stacks and {added_copies} copies added), {refused} refused (home-slot rule is inferred)`. Cancel changes nothing. Disabled when ids-only or not editable. If the preview does not refresh while typing, subscribe to the input's `InputEvent::Change` and `cx.notify()` the view that opened the dialog.
- [ ] **Step 4: Remove the top-bar `All materials…` button** and `open_materials`; the ids-only note reads `Without name tables, adding items and the group buttons are off; quantities of existing slots can still change.`
- [ ] **Step 5: Build and smoke** as in Task 6 with `FEFW_START_PAGE=Convoy`.
- [ ] **Step 6: Checklist.** Convoy section: replace item 6 (All materials) and add a "Convoy: groups (plan 4)" block: groups start collapsed, header shows type and count; click toggles, switching page and back keeps it; search opens matching groups, clearing restores; every type is listed even with 0 items; Set qty… on a weapon group reports all skipped and changes nothing; on a stacking group sets them and is one undo step; Set quantity of all… shows the preview, changing the number updates it; on a nearly full convoy the preview warns, Apply reports refused counts; Cancel changes nothing; Materials' Set quantity of all… does what All materials did; ids-only greys the group buttons.
- [ ] **Step 7: Commit** with message `Convoy: grouped list with Set quantity and Give all`.

### Task 8: Settings, unsaved marker, final check

**Files:**
- Modify: `crates/fefw-app/src/ui/settings.rs`, `crates/fefw-app/src/ui/shell.rs` (`Shell` gains the per-level input entity and `set_budget`; top bar slot label; status bar), `crates/fefw-app/src/model/messages.rs`, `notes/ui-checklist.md` (Settings section, new), `notes/status.md`
- Test: `crates/fefw-app/tests/state.rs` (`unsaved_text`)

**Interfaces:**
- Consumes: `Config::{stat_budget, points_per_level, budget}`, `parse_per_level`, `AppState::budget`, `Shell::store_config`, `gpui_component::switch::Switch`.
- Produces:
  - `Shell::set_budget(&mut self, on: bool, per_level: u16, cx: &mut Context<Self>)`: writes both config fields, `store_config`, copies `config.budget()` into `state.budget`, notifies. Never edits a slot.
  - `model::messages::unsaved_text(n: usize) -> String`: `0` → `""`, `1` → `1 slot unsaved`, `n` → `{n} slots unsaved`.

- [ ] **Step 1: Write the failing test** `tests/state.rs::unsaved_text_counts` with the three cases above. Run → FAIL. Implement. Run → PASS.
- [ ] **Step 2: Settings section "Stat budget".** Under Accent colour: a `Switch` labelled `Stat budget` (checked = `config.stat_budget`), a `Points per level` input (80 px, committed on Enter/blur through `parse_per_level`, inline error on refusal, the stored value restored on blur after an error), and the muted line `Limits each unit's 9 stat gains (HP included) to level × points per level. Units already over the limit are left as they are and can only be lowered.` The input stays editable while the switch is off.
- [ ] **Step 3: Unsaved marker.** Top bar slot button label gets ` ●` when the current slot is dirty; the existing `● N unsaved` text uses `theme.warning` instead of muted. Status bar: `unsaved_text(dirty)` right before the names count, visible on every page.
- [ ] **Step 4: Build and smoke** with `FEFW_START_PAGE=Settings`.
- [ ] **Step 5: Checklist.** New "Settings: stat budget (plan 4)" section: switch off by default; switching on shows `Points N / B (level L × 5)` on Units at once and changes no unit (Undo stays grey); a unit over budget shows the line in red, raising is refused with the message, lowering works; `0`, `51`, `x` refused inline; `12` changes the budget at once; restart keeps both settings; an old `settings.json` without the keys opens with the switch off and 5. Plus "Unsaved marker": edit anything → slot button shows `●`, the top-bar count is coloured, the status bar says `1 slot unsaved` on every page; Save clears all three.
- [ ] **Step 6: Final check.** `cargo test --workspace` (all pass; note the new count), `cargo clippy --workspace -- -D warnings` clean, `git grep` the diff for any dump-derived word (item names, keys) in tracked files: none. Update `notes/status.md` plan position (plan 4 built, awaiting the user's UI pass with the plan-4 checklist sections).
- [ ] **Step 7: Commit** with message `Settings: stat budget switch; unsaved marker on every page`.
