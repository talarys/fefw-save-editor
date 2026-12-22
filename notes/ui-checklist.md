# UI checklist (manual)

Run against a copy of a save folder, not the real one: `fefw-save-editor --dir <copy>`.
A section is added per page as it lands.

## Shell (gpui-kit remake)
1. The window opens at 1200x800 and cannot shrink below 960x640. The app draws its own title bar: drag it to move the
   window, double-click to maximize; minimize/maximize/close sit at the right.
2. Title bar: app name, the slot button (slot name, a dot when it has unsaved changes; click: grouped slot list with
   the current slot highlighted, Escape closes without switching), then `N unsaved`, Undo/Redo icons (tooltips name
   the shortcut) and Save (greyed when nothing changed). Click each of them: they act (they used to do nothing:
   Windows treated a press on them as a window drag). Ctrl+Z / Ctrl+Y / Ctrl+S still work. Dragging the empty part
   of the bar still moves the window. `tools/titlebar-hittest.ps1` checks the controls are click areas.
9. Click into any number box first, then mouse wheel over it (stats, level, EXP, gold, renown, karma, playthrough, support points, flag
   value, convoy quantity, Settings points per level, the quantity in the item picker and the convoy group dialogs):
   wheel up adds 1, down takes 1, stopping at the field's limits; the page does not scroll while the box is focused. Over a box you have NOT clicked into, the wheel changes nothing and the page scrolls normally. The value is written
   about half a second after the wheel stops, through the same checks as typing (budget/level refusals show the red
   message), and a whole burst is one undo step.
10. Scroll bars are visible on every scrolling area: page content, unit list, convoy, flags and supports lists, the
   item picker and the slot list.
3. Sidebar: icons and names, the current page has a filled highlight. Settings sits under its own "Editor" group.
4. Banner (ids-only, unreadable slots, changed on disk): a yellow band with a warning icon under the title bar.
5. Status bar: last status on the left; unsaved count (yellow, with a dot) and names count on the right.
6. Dialogs name their result: `Quit without saving` / `Discard changes` / `Reload` are red; Escape or Cancel leaves
   without changes and focus goes back where it was.
7. Before a folder is loaded: a centered "Loading saves..." state; with no folder, "No save folder open" and
   `Pick folder...`.
8. Light and dark themes: every surface follows (Settings > Theme).

## Units
1. Open Units. The list shows the party; withdrawn units (if any) come last and are marked.
   Pick one: its form fills in. A withdrawn unit shows the read-only line and every field and button is disabled.
2. Type in the search box: the list narrows as you type (name, key or hex id). Clear it: all units are back.
3. Level and EXP in level sit on one row. Level field: type `30`, Enter. The list row and Undo/Save light up; EXP in
   level keeps its number (the stored EXP total moves with the level). One Undo brings back both level and EXP.
4. Bad input (`abc`, `0`, `100` for level; `100` for EXP): a red message under the field, nothing changes, Undo does not light up. (Stat input: see the next block.)
5. Set the same level again: nothing is recorded (Undo stays as it was).
6. Click away from a field with half-typed text, then back: it shows the stored value, not the old text.
7. Items tab: Change opens a picker filtered to the item's type; tick "any type" to widen it; search narrows it; click an entry to apply.
   Remove drops the item; Add item appends. Other units are untouched and the same unit stays selected.
8. Classes tab: Change class; the note says weapons and class skills stay. The class list is read-only.
9. Skills tab: click a skill chip to remove it; Add skill opens the picker.
10. Undo twice restores both edits and the form follows. Redo reapplies.
11. Ctrl+S: status bar names the backup (`<slot>.bak`); reopen the app: the change is there.
12. Ids-only mode (start with `--ini` pointing at a missing file): names show as `unknown 0x...`, pickers are empty, the banner offers "Pick folder...", editing numbers still works.
13. Switch slot in the slot picker: the unit list reloads for that slot; a half-typed value is dropped.

### Units: layout (gpui-kit remake)
1. The list is a fixed column: search box (Ctrl+F focuses it, x clears it), rows with name and `Lv N` on the right,
   `withdrawn` tag, filled highlight on the selected row, `N units` / `N of M units` at the bottom. Up/Down while the
   search box has focus moves the selection.
2. The detail has a header (name; class, level and id under it; `read-only` tag on withdrawn units) and sections:
   Level (Level and EXP in level on one row, with Max HP and growth seed on the section's right), Stats, then
   Items/Classes/Skills tabs.
3. Nothing stretches across a wide window: content stops at a fixed width; stat sliders stay inside their column and
   the number boxes line up in two columns (HP's box lines up with the right column).
4. Errors show under their field with an icon (Level and EXP errors under the shared row).
5. Items: one row per item (name, forge tag, hex id, `Change...`, `Remove`) and `Add item...` under the list.
   Skills: chips with an x (tooltip "Remove ..."), `Add skill...` at the end of each list. Classes: current class with
   `Change class...`, the read-only class list under it. Pickers: search box, `Any type`, rows with name and hex id.

### Units: stats (plan 4)
1. Stats show as sliders: HP full width on top, then Str/Mag, Dex/Spd, Def/Res, Cha/Lck side by side. The slider maximum is the unit's level.
2. Drag a slider: it stops at the level; the number box follows. Letting go is one undo step (Undo lights up once).
3. Type a value above the level (or `-1`, `abc`) in a stat box, Enter: red message, nothing changes.
4. Click a slider, then arrow keys: +-1 per press; Shift+arrow: +-5; Home/End: the ends. Each key press is one undo step.
5. Lower a unit's level below one of its stats: the slider still shows the full value, tagged `above level`; lowering works, raising is refused. A negative stored value is tagged `below 0 (stored)`.
6. `Reset to loaded` (bottom right of the Stats card) puts the 9 stats back to the values of the last load/save in one undo step; level, class and items stay. Greyed when nothing changed and on withdrawn units.
7. The line `Points N` above the grid is the sum of the 9 stats (red and with the budget when the budget is on, see Settings).

## Convoy
1. Open Convoy. Header: `Convoy`, `N items · F free slots` under it, search box and `Add item...` on the right. Below,
   one card per item type (chevron, name, count tag, `Set quantity...` and `Set quantity of all...`); the cards stop
   at a fixed width. Rows sit on fixed columns: slot number, name, forge tag, `per copy` / `stack` with an `inferred`
   badge, quantity.
2. Search (Ctrl+F focuses it, x clears it) narrows the rows; no match shows "No items match". Scroll: smooth, scroll bar visible.
3. Click a row: it is highlighted and its quantity becomes a box with `Set` and a remove (bin) button. Type a
   quantity, Enter (or Set): it changes; 0 removes the row; 1000 or text gives a red message. The wheel steps it.
   The bin clears the slot. Clicking inside the selected row keeps half-typed text.
4. Add item: pick an item, set a quantity, click it. A weapon-type item adds that many copies in free slots (quantity 1 each). A stacking item adds to its stack or into its own slot.
   If the app cannot tell which slot a stacking item belongs in (few stacks around it), it says so and changes nothing.
5. Add more copies than free slots: refused with a message, nothing changes.
6. (Replaced by the group buttons, see the next block.)
7. Undo restores each step; Ctrl+S then reopen: the convoy keeps the changes.
8. Ids-only mode: Add item and the group buttons are greyed out; a warning line (icon + text) explains it; changing a quantity of an existing row still works.
9. Damaged list (only if a slot has the same stack twice): yellow warning with an icon, all controls off. Game-written saves are not flagged.
   A save with no convoy shows a "No convoy" empty state.
10. Known gap: a few consumables are kept one per slot by the game; adding one of them puts it in a slot the game ignores.

Tip: `FEFW_START_PAGE=Player` (or Supports, Flags, ...) opens that page first.

### Convoy: groups (plan 4)
1. Groups start collapsed; each header shows the type and its item count. Click the chevron/name: it opens/closes (an empty type says "No items of this type."). Switch page and back: it stays as left.
2. Search opens the groups that have a match and shows only those rows; clearing the search brings back your open/closed state. Every type is listed even with 0 items.
3. `Set qty...` on a weapon group: the dialog preview says everything is skipped; Apply changes nothing. On a stacking group: sets the stacks already present, status bar reports set/skipped, one undo step.
4. `Set quantity of all...` shows "Set quantity of each to N" and a preview (sets, adds, free slots); changing the number updates the preview at once. Apply: status `N items set to N (...)`. Per-copy items are topped up to N copies, never beyond, never removed.
5. On a nearly full convoy the preview shows a yellow warning with the refused counts; Apply reports them. Cancel or Escape changes nothing and focus goes back. A bad quantity (`1000`, `x`) shows a red message and disables Apply. Enter in the quantity box applies.
6. Materials, `Set quantity of all...` does what the old All materials did. Undo restores in one step.
7. Ids-only mode: the group buttons are greyed.

## Player
Layout (gpui-kit remake): header shows lord and part/chapter; "Run" card holds Gold, Renown EXP, Karma shards, Playthrough (number boxes, Set button, mouse wheel steps by 1); "Run settings" card holds Difficulty and Mode as segmented controls plus the note. Missing wallet/settings show a warning line and disable the boxes. Scroll bar at the right edge.
1. Open Player. Header shows lord (or `route <code>`), part and chapter. Gold, Renown EXP, Karma shards and Playthrough show the stored numbers.
2. Gold: type `123456`, Enter (or Set): Undo/Save light up. Click away from a half-typed value: the stored value comes back.
3. Bad input (`-1`, `abc`, `4294967296`, empty): red message under the field, nothing changes, Undo does not light up. Same value again: no undo step.
4. Difficulty and Mode: the current one is highlighted; click another: it changes at once, Undo restores. Playthrough: type a number, Enter.
5. A stored value outside the listed ones appears as an extra `unknown (n)` button and stays selected.
6. The note under the settings says they are written into every copy inside the slot.
7. Undo, Redo follow the page. Ctrl+S then reopen: gold and difficulty are as saved (playthrough re-read: reopen shows the number you set).
8. Switch slot: all fields reload for that slot; half-typed text is dropped.

## Supports
Layout (gpui-kit remake): list pane on the left (search with clear button, rows `A - B`, level letter, points, pair count at the bottom, scroll bar), detail page on the right (header with pair, Support card with level, next level, points box with wheel, Set level segments; Conversations card with chips and the inferred note). Ids-only: warning line, search and recorded conversations only.
1. Open Supports. The list shows pairs as `A - B`, a level letter (`-`, C, B, A, S), points and "next at N" (or "max"). Search narrows by either name, key or hex pair id.
2. Select a pair: the right panel shows the points field, five level buttons (current one highlighted) and the conversations as chips (`C seen`, `B not seen`...). An "inferred" badge on chips means the flag names are not read from the game data.
3. Type points (`400`), Enter or Set: level letter and "next at" update; Undo/Save light up. `3201`, `abc`, empty: red message, nothing changes.
4. Click a level button (e.g. A): points jump to that level's start (0 / 400 / 1400 / 2400 / 3200). Same level again: no undo step.
5. Undo restores points; other pairs never change.
6. Ctrl+S then reopen: the points are as saved.
7. Ids-only mode: the page says "Support points could not be located in this save." and lists nothing editable (recorded conversations only appear with name tables).
8. Switch slot: selection clears and the list reloads. Conversation chips are view only (flags are edited on the Flags page).
9. A pair hash that no known pair explains would show as `unknown 0x...` at the end of the list (not expected in normal saves).

## Flags
Layout (gpui-kit remake): toolbar (search with clear button, "Changed this session" toggle, "N of M flags"), a value editor line for the selected flag (name, value box with wheel, Set, error), then the table with column headers (Name, Original id, Hash, Value, changed tag) and a scroll bar. Table width is capped on wide windows.
1. Open Flags. Columns: name (inferred badge where the name is inferred), original id, hash `0x........`, value. The top bar shows "N of M flags". Unnamed flags read `unknown 0x...` and come last.
2. Scroll the whole list fast (about 60,000 rows in a full save): no stutter.
3. Search (Ctrl+F focuses it): narrows as you type; matches name, original id and hex hash (with or without `0x`). Clear it: everything is back.
4. Click a row: its value appears in the Value box. Type a number (decimal or `0x` hex), Enter or Set: the row shows `changed`, Undo/Save light up. A value of 255 or more works.
5. Bad input (`x`, `2147483648`, `-5`, empty): red message, nothing changes, Undo does not light up. Same value again: no step.
6. "Changed this session" (toggle, highlighted when on): lists only flags that differ from the file as loaded/last saved. Undo the edit: the list is empty again. After Ctrl+S the edited flag stops being "changed".
7. Edit then switch slot: the selection clears; the other slot's flags show.
8. Ids-only mode: every flag is `unknown 0x...`; search by hex still works.
9. Ctrl+S then reopen: the flag value persists.

## Settings (gpui-kit remake)
1. Sections Appearance (Theme Dark/Light and Accent colour as segmented choices, the current one highlighted), Stats
   (stat budget), Files (save folder with `Change folder...`, names report with `Rebuild names`). Labels line up in one
   column; help text sits under its control.

## Settings: stat budget (plan 4)
1. Settings has a `Stat budget` switch (off by default) and `Points per level` (5). An old settings file without the keys opens with the switch off and 5.
2. Switch on: Units shows `Points N / B (level L x 5)` at once; no unit changes (Undo stays grey).
3. A unit over budget shows the line in red; raising a stat is refused with the message, lowering works.
4. Points per level: `0`, `51`, `x` give a red message under the field and change nothing; leaving the field restores the stored number. `12` changes the budget at once.
5. Restart: both settings are kept.

## Unsaved marker (plan 4)
1. Edit anything: the slot button shows a dot, the top-bar `N unsaved` is yellow, the status bar says `1 slot unsaved`, on every page.
2. Save clears all three.
