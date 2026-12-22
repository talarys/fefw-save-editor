# Fortune's Weave Save Editor (Rust + gpui): design

Date: 2026-12-20. Status: approved 2026-12-20.

## Intent

A save editor for **Fire Emblem: Fortune's Weave** as played through the PC recomp (`fefw-recomp`), written in Rust
with a modern, good-looking interface and good usability. The user wants to edit their own playthrough without the
Python/Tkinter reference editor's dated look and clunkiness.

Reference: [Antiadvocate/fefw-editor](https://github.com/Antiadvocate/fefw-editor) (Python, Tkinter, ~15,000 lines,
15 pages). It works with the user's recomp saves. It is used to learn the save format and the game's rules; it has
**no licence**, so its code and its bundled JSON name tables are not copied. We write our own code and build our own
name tables from the user's dump.

## Goals (version 1: the core)

1. Open the recomp's save folder, list the slots with lord, part and chapter, and edit them.
2. Five pages: **Units**, **Convoy**, **Player**, **Supports**, **Flags** (details below).
3. Never corrupt a save silently: every write is verified, every first write keeps the original, every save keeps a
   backup.
4. Feel modern and fast: smooth scrolling over thousands of rows, instant search, undo/redo, keyboard shortcuts.
5. Show real names, including content added by the user's mods.

## Non-goals (version 1)

- The other ten reference pages (Classes batch editing, Mounts, World map, Tutorials, Blessings, Fast travel,
  Functions, Deeds, Boons, Random) and story/chapter jumping. They come later on the same engine.
- Adding, copying, removing or renumbering units; restoring recruitment or withdrawn units.
- Mirroring edits into the route's other saves.
- Editing enemy/NPC records.
- Snapshots of the whole folder (backups cover v1).
- Official macOS/Linux builds. Nothing should be Windows-only without reason, but only Windows is tested.

## Anti-goals (a failure even if it "works")

- A save the game can't load, or loads wrongly, with no warning from the editor.
- Losing a game save that landed between two editor saves.
- Overwriting a slot the game wrote after we loaded it, without asking.
- A UI that stutters or freezes on the Flags or Convoy lists.
- Unknown ids shown as blank or guessed names. Unknown is shown as `unknown 0x…`.

## Constraints and facts

- **Save location:** `<recomp>\save\account\<account-id>\000\`. On this PC:
  `S:\Recomps\Fire Emblem Fortune's Weave\save\account\0100000000000000706d635257464546\000\`.
  Slots: `Auto`, `Route_<lord>`, `Chapter_<lord>_<part>_<chapter>`, `Part_<lord>_<part>`, `Manual1`, `Manual2`,
  `Global` (64 bytes, not edited). The recomp's `fefw.ini` sits in the recomp folder and names the `romfs`, `mods`
  and `save_dir` paths.
- **Container format** (checked against this PC's `Auto`): u32 magic `0xCDEFBCDD` at 0x000 and 0x104; 0x004 = 0xE0;
  0x008 = FNV-1 32 over `file[0x20:0x100]`; 0x100 = file length − 0x104; 0x108 = zstd frame length; 0x10C = FNV-1 32
  over the decompressed payload; 0x110 = 3; zstd frame from 0x124 to EOF.
- **Payload:** a tree of blocks (Header, GameUserData, UnitPool, Transporter, Data, …) whose records point at each
  other with 24-bit pointers. When a list changes size, every pointer after it must be rewritten. Ids are the low 32
  bits of FNV-1 64 over the UTF-8 id string (`PID_…`, `JID_…`, `IID_…`, …). The reference's `fefw_core.py` is the
  primary source for this layout; `fefw_save.py` and `fefw_layer.py` hold the older scanning code and the id rules.
- **Game data:** base romfs at `nup_dump\updates\131072\romfs` (has `GameData\*.bin`, `Msg\`). Mods live in
  `mods\<name>\`. The data mods share one JSON patch format (`romfs\GameData\Classes\<id>.json`; see Name tables);
  several mods are code-only DLLs whose added content has no data file to read.
- **The reference editor has already been used on these saves:** `Auto.bak`, `Auto.bak30…38` and `_snapshots\` exist.
  Our backups use the same naming so the two editors can be used side by side.
- **Toolchain:** Rust 1.100.1 (pinned in `rust-toolchain.toml`; gpui-macros 0.3.0 does not build on 1.99.1). gpui 0.3.0 and gpui-component 1.0.0 on crates.io, pinned to exact versions.
- **Private data stays out of Git:** saves, the dump and generated name tables are never committed.

## Approaches considered

UI library (the user's choice between the two they named):

1. **gpui + gpui-component (chosen).** Polished components out of the box (virtualised tables, sidebar, inputs,
   selects, themes), which matters most for "modern and good-looking" and for the big lists. Cost: a young API that
   changes often, thin docs. Handled by pinning exact versions and upgrading on purpose.
2. **iced.** More mature and better documented; its message style suits undo/redo. Cost: no built-in table, and a
   polished look needs much more custom styling. Not chosen.

Name tables:

1. **Built from the user's dump and mods on first run (chosen).** Correct for the user's game version and mods, and no
   unlicensed data is redistributed.
2. Ship the reference's JSON tables. Ruled out: no licence, and they don't know the mods.

Undo:

1. **Whole-payload snapshots per edit (chosen).** A decompressed payload is a few hundred KB, so keeping the bytes from
   before each edit is cheap and can never get out of step with the data.
2. Inverse operations per edit type. More code, and each edit type is a chance to get undo wrong. Not chosen.

## Design

### Workspace

```
crates/fefw-save   save engine: container, payload tree, typed views and edits. No UI, no file dialogs.
crates/fefw-data   name tables: builds them from romfs + mods, loads them, looks ids up.
crates/fefw-app    the gpui application.
```

`fefw-save` and `fefw-data` are plain libraries with their own tests; the app only calls their public API.

### Save engine (`fefw-save`)

- `SlotFile::read(bytes) -> Result<SlotFile>`: checks magic and both checksums, decompresses. `to_bytes()`:
  recompresses, recomputes lengths and checksums.
- `SaveTree` over the payload: the block table, the object tree and every pointer, with edits that resize a record
  and rewrite all pointers after it.
- **Where each view comes from in the reference:** the tree, units, items, skill lists, convoy and flags are
  tree-based in `fefw_core.py`; gold sits at a fixed offset in GameUserData (`fefw_layer.current_gold`,
  `core.user_data`, `core.GOLD_AT`); run settings via `read_settings`; support points are a table found inside
  GameUserData (`supports.find_table`), and support conversations are flags (`supports.present_flags`). Renown and
  Karma Shards: locate in the reference's Player page code. Port the tree-based path wherever one exists. The first
  plan task confirms each location against the user's slots before any page work starts.
- Typed views and edits for v1: settings (gold, renown EXP, Karma Shards, difficulty, mode, playthrough number), units
  (id, level, EXP, current/max HP, nine stat gains, current class, class list, items, skill/art lists, withdrawn
  marker), convoy, supports, flags.
- Run settings (difficulty, mode, playthrough number) are written into every copy inside the slot, as the reference
  does; everything else edits only the live data.
- **Verification before any write** (each edit declares what it expects: changed values, and the expected list
  sizes for edits that add or remove entries): after building the new file, read it back with `SlotFile::read`, re-parse the
  tree, and check that the edited values read back as set and that the unit, convoy and flag counts are what the
  edit intended. Any mismatch aborts the save for that slot with a clear message.
- **Tests:** copies of the user's slots go in `fixtures/` (git-ignored). Round-trip: read and write each slot
  unchanged and get an identical payload, which also re-reads cleanly. One test per edit type: edit, write, re-read,
  check the value and that nothing else in the payload changed except the intended bytes and pointers.

### Name tables (`fefw-data`)

- On first run (or from Settings → Rebuild names) the app reads `fefw.ini` to find the romfs and mods, and builds the
  tables: units (incl. generic soldiers), classes, items (with type and forge level), skills/arts, flag names
  (English beside the original Japanese id), support pairs. The reference's `build_*.py` and `msbt.py` show which
  files hold what and how the message files are read.
- Mods (revised 2026-12-22 after surveying the mods on this PC): the data mods ship no base-format romfs files to
  layer. They all use one JSON patch format (`romfs/GameData/Classes/<id>.json`): `table_patches` rows keyed by
  string keys (`IID_…`, `SID_…`, `PID_…`, `JID_…`), `msbt_patches` (label to text per language), and
  `custom_skills` / `classes`. One JSON patch reader covers every data mod; the bond CSV only repeats its JSON and is
  not read. The save id of a key is the low 32 bits of fnv1_64 over the key string. Content added only by mod code
  (DLLs) has no data to read and shows as `unknown 0x…`. The reader is a small, separate module so other mod formats
  can be added later.
- The tables are stored as one file in the app's data folder (`%APPDATA%\fefw-save-editor\names-<hash>.bin` or
  JSON), keyed by the inputs, so they rebuild when the dump or mods change.
- Lookups never fail: an unknown id comes back as `unknown 0x…`.
- If no dump is found, the editor still works with ids only and shows a banner offering to pick the folder.

### Files and safety

- **Finding saves:** remembers the last folder. First run: looks for a recomp `save\account\*\000\`
  next to a `fefw.ini` in common places, else asks with a folder picker. The reference's Eden path is also checked.
- **Nothing is written until Save** (Ctrl+S saves every changed slot).
- **Backups** (same scheme as the reference): the first save of a slot keeps the untouched original as `<slot>.bak`;
  every later save keeps the file it replaced as `<slot>.bakN` (highest = newest). At most 10 per slot: `.bak` plus the
  9 newest numbered ones; older numbered ones are deleted.
- **Atomic write:** write to a temp file in the same folder, then replace.
- **Game running:** if `fefw.exe` is running, Save asks before writing.
- **External changes:** on window focus and before Save, each slot's modified time and size are checked. An unedited
  slot that changed on disk is re-read silently; an edited one triggers a warning before Save overwrites the game's
  newer file. F5 reloads everything (asks first if there are unsaved edits).

### Interface (gpui-component)

```
┌──────────────────────────────────────────────────────────────────────────┐
│ [★ Auto · Kai P1 Ch9 ▾]  ●2 unsaved          [Undo][Redo]  [Save Ctrl+S] │
├────────────┬─────────────────────────────────────────────────────────────┤
│ Units      │ ┌ Search… ─────────┐  ┌ Hraesvelgr ─────────────────────┐  │
│ Convoy     │ │ ● Ishmael   Lv12 │  │ Class [Swordmaster ▾]  Lv [12]  │  │
│ Player     │ │   Leda      Lv10 │  │ EXP [43]/100   HP [31]/[34]     │  │
│ Supports   │ │   ...            │  │ Str [+8] Mag [+2] Dex [+9] ...  │  │
│ Flags      │ │   (withdrawn)    │  │ [Items] [Classes] [Skills]      │  │
│            │ └──────────────────┘  └─────────────────────────────────┘  │
│ ⚙ Settings │                                                             │
├────────────┴─────────────────────────────────────────────────────────────┤
│ Saved Auto · backup Auto.bak39                          names: 12,431 ✓ │
└──────────────────────────────────────────────────────────────────────────┘
```

- **Slot picker** at the top: `★ Auto · Kai P1 Ch9` (lord, part, chapter read from the save; ★ marks Auto; ● marks
  unsaved). Chapter checkpoints are grouped under their lord. Auto opens first. Each slot has a one-line hint of when
  the game uses it ("The game continues from this save" on Auto; "Used when you go back in time to this chapter" on
  chapter checkpoints; "Used when you switch back to this lord" on Route saves), so nobody edits a slot the game
  won't load without knowing.
- **Sidebar** for pages; **list + detail** inside each page; dark theme by default, light available, accent colour.
- **Search** fields filter as you type; every word must match English name, Japanese id or hex id
  (`silver bow`, `+3 sword`).
- **Pickers** for items, classes and skills: searchable popups with type filters; inventory slots only offer items of
  the same kind unless "any type" is ticked.
- **Numbers** are validated to their stored range (u8/u16/u32) and to game rules where known (EXP 0–99, current HP ≤
  max HP); out-of-range input is refused inline, not clamped silently.
- **Labels:** values the reference marks as inferred stay marked as inferred here.
- **Keys:** Ctrl+S save, Ctrl+Z / Ctrl+Y undo/redo, Ctrl+F search, Ctrl+Tab next page, F5 reload, Enter to pick.
- **Status bar:** last action, backup made, name-table state.
- Quitting with unsaved edits asks first.

### Pages (v1)

- **Units:** party units (withdrawn ones marked, read-only in v1). Level, EXP within the level (0–99), current and max
  HP, the nine stat gains (stored as gains on top of class and personal bases; the page says so), current class and
  class list, carried items with uses/forge level, skill and art lists. Growth seed shown read-only. Changing a class
  does not recalculate weapons or class skills; the page says so.
- **Convoy:** the list of slots, one per item kind (1,329 in the base game; the count follows the game's item count and is read from the save, e.g. 1,333 on the user's PC); per-copy items (weapons, tomes, staves, shields, items
  with uses, Elixirs, Linking Rocks/Balls, the six manuals) take one slot per copy. Add item (to its own slot), remove,
  change quantity, "All materials…" (stock all 128 materials at one quantity). A damaged list (from old reference
  versions) is detected and the page goes read-only with an explanation; repair is a later version.
- **Player:** gold, renown EXP, Karma Shards, difficulty, mode, playthrough number. Shows lord, part, chapter.
- **Supports:** pairs with points, current level and next-level requirement; recorded conversations.
- **Flags:** virtualised table of every named save variable: English name, original Japanese id, hex hash, value.
  Search, edit value, filter to "changed this session". Unnamed flags show as `unknown 0x…`.

### Project notes

`CLAUDE.md` at the root holds the layout and how to work here; `notes/status.md` holds where things stand and what's
next.

## Calls made for the user (correct any)

- Rust workspace of three crates, so the risky save logic is tested without the UI.
- Name tables built from the dump plus mods, stored in `%APPDATA%\fefw-save-editor\`.
- Undo by payload snapshots; one undo history across all slots, cleared on reload.
- Backup naming identical to the reference editor's.
- Withdrawn units visible but read-only in v1.
- Dark theme by default.
- Mod names: the data mods' JSON patch files; DLL-only content stays
  `unknown 0x…`.
- Slot hints say when the game loads each slot; editing touches only the picked slot.
- Windows only for testing.

## Left to the builder

- Exact gpui-component widgets and theme values.
- Name-table storage format.
- How each typed view maps onto the tree (follow `fefw_core.py`).
- Test fixture selection (which slots cover which cases).
