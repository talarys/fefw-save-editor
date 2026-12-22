# UI round 2: stat sliders, stat budget mode, grouped convoy

Date: 2026-12-22. Builds on `2026-12-20-fefw-save-editor-design.md` (the v1 app is built; this is the first improvement
round, driven by the user's first look at the app).

## Intent

The user wants to play with deterministic stats of their own choosing while keeping the game's difficulty, and wants the
app to be faster and clearer to use. Three asks, in the user's words: sliders for the 9 stats with the unit's level as
the maximum; the convoy grouped by item type, with a quantity per group and a "give all" per category; and a Settings
mode that limits a unit's stat points to level × a number set in Settings (default 5).

## Goals

- Stats are edited with sliders, 0 up to the unit's level, with the value shown and typeable.
- Optional stat budget mode: points used / budget visible on the unit; sliders stop where the budget runs out.
- Convoy shown as collapsible groups by item type, each with its item count, "Set quantity…" and "Give all…".
- Smaller UX improvements the user left to us (below).

## Non-goals

- No change to the save engine's rules or its stored ranges (a stat gain is still 0–255 in the file).
- No budget enforcement on anything other than the 9 stat gains (not skills, items, level, EXP).
- No forced correction of existing units; nothing is changed on load or save.
- No new pages.

## Anti-goals

- A mode that silently rewrites units that are over budget.
- Giving the user a slider range that cannot represent a value already in the file (hide data).
- "Give all" filling the convoy with per-copy items until no room is left for anything else without saying so.

## Decisions made with the user

- Points = the sum of the 9 stat gains shown in the editor, HP included.
- Budget = unit level × a number in Settings; default 5; switch off by default. Settings holds both the switch and the
  number.
- A unit already over budget is left as it is.
- Stat slider layout (the user's symmetry): HP in one full-width row on top, then four rows of two:
  Str / Mag, Dex / Spd, Def / Res, Cha / Lck.
- Convoy: collapsible groups by item type; per group "Set quantity…" and "Give all…"; counts in the header.

```
Stats                                  Points 38 / 50   (level 10 × 5)
HP   [==========o---------------]  5
Str  [=====o----]  5     Mag  [o---------]  0
Dex  [====o-----]  4     Spd  [=====o----]  5
Def  [====o-----]  4     Res  [===o------]  3
Cha  [o---------]  0     Lck  [==o-------]  2            [Reset to loaded]

▾ Swords (14)                 [Set qty…] [Give all…]
▸ Tomes (22)                  [Set qty…] [Give all…]
▾ Materials (128)             [Set qty…] [Give all…]
```

## Approaches (the user handed us the how; these are our calls)

1. **Model rules in `fefw-app/src/model`, thin views (chosen).** Budget and slider-limit rules are pure functions with
   unit tests (`budget(level, per_level)`, `points(stats)`, `slider_max(level)`, `can_set(stat, new, state)`); gpui
   views only draw. Same pattern as the existing pages; testable without a window.
2. Put the budget rule in the engine (`fefw-save`). Rejected: the budget is an editor preference, not a file rule; the
   engine keeps its 0–255 check and stays UI-free.
3. Enforce only in the UI (no model rule). Rejected: untestable and easy to bypass through the text field.

## Behavior (our calls, to be checked by the user)

- **Slider max** is the unit's level. If a stored gain is above the level, the slider shows the real value (the track
  extends to it), marked as above level; lowering is allowed, raising above the level is not.
- **Budget on:** `can_set` allows a change if the new total ≤ budget, or if the change lowers the stat (a unit over
  budget can always be lowered). While a unit is over budget, raising any stat is refused with a short message.
- **Level change:** raising the level raises the budget and the slider maximum; lowering the level changes no stat.
- **Budget off:** sliders still stop at the level; the number field still accepts typed values within the same limits.
  (The old 0–255 text-box freedom goes away in the UI; the engine still accepts it.)
- **Reset to loaded:** one button restoring the nine stats of the selected unit to the values from the last
  load/save (as one undo step).
- **Convoy groups:** by `ItemInfo` kind. Labels come from the name tables where they name a kind; otherwise "Type <n>".
  Collapsed state is remembered for the session. Search filters inside groups and opens matching groups.
- **Set quantity (group):** sets the quantity of every item of that group already in the convoy; per-copy items keep
  their copy count (quantity applies to stacking items only); forged copies are untouched. Reports N set, N skipped.
- **Give all (group; user's decision: per item type, and it asks how many):** a dialog asks "how many of each?", then
  adds every item of that type (including mod items) at that quantity. Stacking items are stacked at that quantity;
  per-copy items get that many copies each. The dialog shows how many free slots the request needs against how many
  exist; whatever is refused (no known home slot, no free slot) is counted and reported, as "All materials" does today,
  and nothing is changed if the user cancels. The existing "All materials…" button becomes the Materials group's
  "Give all…".
- The home-slot and materials rules stay marked as inferred.

## Other UX improvements (our proposals; the user said to suggest)

- A pinned "points used / budget" line next to the stats, red when over.
- An unsaved-changes marker on the slot and a count in the status bar (the shell already has one; make it visible
  on every page).
- Keyboard: arrow keys nudge a focused slider by 1, Shift+arrow by 5.
- Defaults and wording in Settings: "Stat budget" switch, "Points per level" number (1–50), with a one-line
  explanation.

## Constraints

- gpui 0.3.0 / gpui-component 1.0.0, Rust 1.100.1 (pinned). If gpui-component has a usable slider use it; otherwise
  build a small slider view. Either way the value logic lives in the model layer.
- The repo is public: no dump data, mod names or text in tracked files, tests or commit messages.
- The user tests the UI by hand; a short smoke run plus an updated `notes/ui-checklist.md` section per change.
- Settings are stored in the app's `settings.json`; new keys must default so old files still load.

## Calls made after the builder check (ours, to be checked by the user)

- `can_set` lives in `model::units::set_stat`, so every caller (slider, typed field, reset) is checked; the budget
  settings are added to `AppState` (loaded from `settings.json`, defaults when missing).
- "Reset to loaded" uses a per-slot baseline of the unit's stats captured when the slot is loaded or saved; it is one
  undo step and does not touch other fields.
- A stored negative stat gain is shown as stored (marked), the slider track extends down to it, and only raising it is
  allowed. HP is treated like the other eight stats (0..level); the existing "max HP must end up 1..=HP_MAX" check stays.
- Group labels: a small fixed table of generic kind names in the app (weapon types, consumables, materials, and so on;
  no dump-derived text), "Type <n>" for any other kind.
- Stacking vs per-copy and forged copies use the existing convoy model (`own_slot`, forge level); the quantity maximum
  stays the existing 999, and an over-maximum request is refused, not clamped.
- Which "level" caps the sliders and the budget: the unit's level as shown in the editor (user hasn't said whether
  promotion resets the level; a per-unit "extra levels" number is a later change if it does).

## Left to the builder

- Slider widget choice and exact look, colors, spacing.
- Kind labels for groups beyond the names the tables give.
- Where the budget settings sit on the Settings page.
