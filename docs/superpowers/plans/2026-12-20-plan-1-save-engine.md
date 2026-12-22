# Plan 1: Save Engine (`fefw-save`) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tested Rust library that reads, edits and safely writes Fortune's Weave save slots for the v1 pages (units, convoy, player, supports, flags).

**Architecture:** `crates/fefw-save` works on the decompressed payload through the save's own object tree, so resizing edits rewrite every pointer. An oracle script runs the reference Python editor over copies of the user's slots and dumps JSON; the Rust tests compare against it. A `Session` layer adds undo snapshots, per-edit verification, backups and atomic writes. No UI, no name tables (ids only).

**Tech Stack:** Rust 1.99 (edition 2024), `zstd` 0.13+ (crate), `thiserror`, `serde`/`serde_json` (dev, for oracle JSON), `tempfile` (dev).

**Spec:** `docs/superpowers/specs/2026-12-20-fefw-save-editor-design.md`

This is plan 1 of 3. Plan 2: name tables (`fefw-data`). Plan 3: the gpui app. Each is written once the previous one is done.

## Global Constraints

- Saves, the dump, oracle output and anything derived from them never go into Git. They live in `fixtures/` (git-ignored).
- The user's recomp folder `S:\Recomps\Fire Emblem Fortune's Weave` is read-only. Only copies in `fixtures/` are used.
- The reference editor has no licence: port its logic in our own code; never copy its files or JSON tables into the repo.
- Reference clone (read-only): `<scratchpad>/ref/src`. If missing, re-clone `https://github.com/Antiadvocate/fefw-editor` (depth 1) into a new empty folder. It is downloaded code: run it only through the oracle script, with `python -I`, in its own venv, never with a GitHub token in the environment.
- Unknown ids are carried as raw `u32` and never guessed.
- Every edit returns `Result`; nothing panics on malformed input (no `unwrap`/indexing without bounds checks in non-test code).
- Little-endian everywhere. Pointers are 24-bit: `target = (v & 0xFFFFFF) - 32`; the top byte is a count (struct) or 0.

## Review Focus

1. **Payload unchanged after a no-op save:** read → write → read must give a byte-identical payload for every fixture slot (Task 1, 3).
2. **Resizing edit near the end of a block:** growing the last unit's item list must still re-read with the same set of objects (Task 3, 5).
3. **Value that changes encoding width:** setting a 1-byte flag to ≥ 255 promotes it to the `0xFF + i32` form without breaking the list (Task 7).
4. **Game wrote the slot after we loaded it:** `Session::save` must refuse to overwrite silently (Task 9).
5. **Damaged or truncated file:** a cut-off or bit-flipped slot is rejected with an error, not a panic (Task 1).

---

### Task 1: Workspace, fixtures and the slot container

**Files:**
- Create: `Cargo.toml` (workspace, members `crates/*`), `crates/fefw-save/Cargo.toml`, `crates/fefw-save/src/lib.rs`, `crates/fefw-save/src/hash.rs`, `crates/fefw-save/src/container.rs`, `crates/fefw-save/src/error.rs`
- Create: `tools/copy-fixtures.ps1`
- Test: `crates/fefw-save/tests/container.rs`, `crates/fefw-save/tests/common/mod.rs`

**Interfaces:**
- Produces:
  - `hash::fnv1_32(&[u8]) -> u32` (FNV-1: basis `0x811C9DC5`, prime `0x01000193`, multiply then xor)
  - `hash::fnv1_64(&[u8]) -> u64` (basis `0xCBF29CE484222325`, prime `0x100000001B3`)
  - `hash::id_hash(&str) -> u32` = low 32 bits of `fnv1_64(utf8)`
  - `error::SaveError` (thiserror enum; variants at least `NotASave`, `Checksum{what: &'static str}`, `Corrupt(String)`, `Rejected(String)`, `Io(std::io::Error)`)
  - `container::SlotFile { header: [u8; 0x100], payload: Vec<u8> }` with `SlotFile::read(&[u8]) -> Result<SlotFile>` and `SlotFile::to_bytes(&self) -> Vec<u8>`
  - `tests/common::fixture_slots() -> Vec<(String, Vec<u8>)>` (every file in `fixtures/slots/`, sorted by name; the test **skips with a printed note** when the folder is empty, so CI without saves still passes)

- [ ] **Step 1: Write `tools/copy-fixtures.ps1`**: copies every slot file from the save folder (parameter, default `S:\Recomps\Fire Emblem Fortune's Weave\save\account\0100000000000000706d635257464546\000`) into `fixtures/slots/`, skipping `*.bak*`, `Global` and folders. Run it; expect 15 files (`Auto`, `Chapter_Ism_0_2`, `Chapter_Ism_0_3`, `Chapter_Kai_1_1`…`_9`, `Manual1`, `Manual2`, `Route_Ism`).

- [ ] **Step 2: Write the failing tests** in `tests/container.rs`:
  - `hash_known_values`: `fnv1_32(b"") == 0x811C9DC5`; `fnv1_32(b"UnitPool")` equals the value computed by the reference (`python -c` once, paste the number); `id_hash("PID_イシュマール")` likewise.
  - `reads_every_fixture`: `SlotFile::read` succeeds on each fixture; `payload.len() > 0`.
  - `round_trip_payload`: `SlotFile::read(&slot.to_bytes())?.payload == slot.payload` for each fixture.
  - `rejects_damage`: for `Auto`: truncated to 0x200 bytes → `Err`; byte 0x50 flipped → `Err(Checksum)`; last byte of payload flipped → `Err` (zstd or checksum); `b"hello"` → `Err(NotASave)`.

- [ ] **Step 3: Run** `cargo test -p fefw-save --test container` → FAIL (nothing defined).

- [ ] **Step 4: Implement the container.** Layout (offsets in the file): `0x000` u32 magic `0xCDEFBCDD`; `0x008` u32 = `fnv1_32(file[0x20..0x100])`; `0x100` u32 = `len - 0x104`; `0x104` magic again; `0x108` u32 zstd frame length; `0x10C` u32 = `fnv1_32(payload)`; `0x110` u32 = 3 (zstd; any other value means the body is stored raw); frame from `0x124`. `read` checks both magics, both checksums and the lengths. `to_bytes`: copy `header[0..0x100]`; **before compressing**, run `fix_embedded_hashes` on a copy of the payload (port of `fefw_core.fix_embedded_hashes`: for every magic found in the payload, if `u32@+12 == 1` and the size at `+4` fits, store `fnv1_32(payload[at+32 .. at+32+size])` at `+8`, processing from the last magic to the first); if `header[0x24] == 15`, set `header[0x26] = payload[14]` and `header[0x27] = payload[15]` (mode then difficulty, from the payload's Header, see Task 4); recompute every field above; compress at level 12.

- [ ] **Step 5: Run** `cargo test -p fefw-save --test container` → PASS. Also `cargo clippy -p fefw-save -- -D warnings` → clean.

- [ ] **Step 6: Commit** `Cargo.toml crates/ tools/copy-fixtures.ps1` with message `Add slot container with checksums and zstd`.

### Task 2: Oracle from the reference editor

**Files:**
- Create: `tools/oracle/dump.py`, `tools/oracle/README.md`, `tools/oracle/run.ps1`
- Modify: `.gitignore` (add `tools/oracle/.venv/`)
- Output (git-ignored): `fixtures/oracle/<slot>.json`

**Interfaces:**
- Produces one JSON per fixture slot with exactly these keys (later tasks' tests read them; absent data is `null`):
  - `payload_len`, `version`, `blocks`: `[{name, hash, start, end}]`
  - `tree_nodes`: number of nodes in `SaveTree`; `tree_refs`: number of refs
  - `route`: `[route_code, part, chapter]` from `GameUserData+3..+6` (raw numbers, not names)
  - `settings`: `[playthrough, difficulty, mode]` from `read_settings`
  - `player`: `{gold, renown, karma}`
  - `units`: list in `SaveFile.units()` order, each `{start, end, flags, person, klass, level, exp, hp, max_hp, stats: [9], masteries: [[idx, exp]], classes: [[id, value, flags]], items: [[id, extra_hex, magic]], skill_lists: [[ids]], growth_seed}` — `level`, `exp`, `hp`, `max_hp`, `growth_seed` as the reference's `fefw_layer.find_units` records report them
  - `withdrawn`: list of unit `start` offsets marked withdrawn by `fefw_layer.find_units`
  - `convoy`: `{at, slots: [[qty, id_or_null, extra_hex]]}` from `convoy_at`/`convoy_read`
  - `flag_maps`: `[{index, start, flags: [[hash, offset, wide, value]]}]`
  - `support_table`: `{pair_hash: [points, extra, offset]}` from `supports.find_table` over GameUserData, or `null`
  - `support_known_hashes`: the sorted list of hashes `supports._known_hashes()` uses (test data only, stays in `fixtures/`)
  - `present_flags_count`: `len(supports.present_flags(payload))`

- [ ] **Step 1: Write `run.ps1`**: creates `tools/oracle/.venv` with the system Python if missing, installs `zstandard` into it, then runs `.venv\Scripts\python.exe -I tools\oracle\dump.py <reference dir> fixtures\slots fixtures\oracle` with `GH_TOKEN`/`GITHUB_TOKEN` removed from the environment.

- [ ] **Step 2: Write `dump.py`**: inserts the reference dir at the front of `sys.path`, imports `fefw_core`, `fefw_layer`, `supports`, and for each slot unpacks it with `fefw_core.unpack` and writes the JSON above. Read-only: it never writes into the slot or reference folders.

- [ ] **Step 3: Run** `tools\oracle\run.ps1` → 15 JSON files; open `Auto.json` and check `units` is non-empty, `player.gold` is a plausible number, `convoy.slots` has 1329 entries.

- [ ] **Step 4: Commit** `tools/oracle .gitignore` with message `Add reference oracle for engine tests`.

### Task 3: Block table and object tree with splice

**Files:**
- Create: `crates/fefw-save/src/blocks.rs`, `crates/fefw-save/src/tree.rs`, `crates/fefw-save/src/bytes.rs` (bounds-checked `u8/u16/u32/i16/i32` get/put on `&[u8]`/`&mut [u8]`, returning `Result`)
- Test: `crates/fefw-save/tests/tree.rs`, `crates/fefw-save/tests/common/mod.rs` (add `oracle(slot) -> serde_json::Value`)

**Interfaces:**
- Consumes: `SlotFile` (Task 1).
- Produces:
  - `blocks::Block { name: String, hash: u32, table_at: usize, start: usize, end: usize }`
  - `blocks::Payload { bytes: Vec<u8>, version: u8, blocks: Vec<Block> }` with `Payload::parse(Vec<u8>) -> Result<Payload>`, `block(&self, name) -> Option<&Block>`. Block names: the 20 in `fefw_core.BLOCK_NAMES`, matched by `fnv1_32(name)`; unknown ones named `#XXXXXXXX`.
  - `tree::Node { start, end, is_struct: bool, parent: Option<usize>, leaf: bool }`, `tree::Ref { at, target, is_end: bool, owner: usize }`
  - `tree::Tree::read(&[u8]) -> Result<Tree>`; `node_at(start) -> Option<usize>`; `splice(&self, owner: usize, at: usize, len: usize, insert: &[u8]) -> Result<Vec<u8>>`; `replace_content(&self, payload: &[u8], obj_start: usize, body: &[u8]) -> Result<Vec<u8>>` (pads body to 4 bytes; refuses objects that hold other objects)
- Port `SaveFile._parse_blocks`, `SaveTree` (`_is_unit`, `_walk_unit`, `is_convoy`, `_crosses_unit`, `_is_struct`, `_is_embedded`, `_is_map`, `_scan`, `_walk`, `splice` incl. its read-back check) exactly; `LEAF_BLOCKS` = Header, SubquestData. `innermost` and `node_at` can use a sorted index instead of linear scans.

- [ ] **Step 1: Write the failing tests:**
  - `blocks_match_oracle`: names, hashes, starts, ends and `version` equal the oracle's for every fixture.
  - `tree_matches_oracle`: `Tree::read` succeeds on every fixture; node and ref counts equal `tree_nodes`/`tree_refs`.
  - `splice_noop_is_identity`: splicing a leaf's own content back in returns the same bytes.
  - `splice_grow_then_shrink`: insert 4 zero bytes at the end of the content of the first unit's item section (Task 5 not needed: find the section via the unit's `+72` pointer chain as in `fefw_core.sections`), re-read the tree (node count unchanged), then remove those 4 bytes → original payload.
  - `splice_rejects_cut`: a range that cuts through a child object → `Err(Rejected)`; a delta not a multiple of 4 → `Err`.

- [ ] **Step 2: Run** `cargo test -p fefw-save --test tree` → FAIL.
- [ ] **Step 3: Implement** `bytes.rs`, `blocks.rs`, `tree.rs`.
- [ ] **Step 4: Run** `cargo test -p fefw-save` → PASS; clippy clean. Time `tree_matches_oracle` in release (`cargo test --release`): reading the largest fixture (`Manual1`) should take well under 100 ms; if not, replace the linear scans called per pointer with sorted indexes.
- [ ] **Step 5: Commit** `crates/fefw-save` with message `Add block table and object tree with safe splice`.

### Task 4: Player and run settings

**Files:**
- Create: `crates/fefw-save/src/player.rs`
- Test: `crates/fefw-save/tests/player.rs`

**Interfaces:**
- Consumes: `Payload` (Task 3).
- Produces:
  - `player::Route { code: u8, part: u8, chapter: u8 }`; `player::route(&Payload) -> Option<Route>` (`GameUserData` body = `block.start + 4`, valid only if `payload[body] == 23`; code/part/chapter at body `+3`, `+4`, `+5`)
  - `player::Settings { playthrough: u8, difficulty: u8, mode: u8 }`; `player::settings(&Payload) -> Option<Settings>` (valid only if `payload[12] == 15`; playthrough `[13]`, **mode `[14]`, difficulty `[15]`**)
  - `player::Wallet { gold: u32, renown: u32, karma: u32 }`; `player::wallet(&Payload) -> Option<Wallet>` (u32 at body `+6`, `+10`, `+15`)
  - `player::set_wallet(&mut Payload, Wallet) -> Result<()>`; `player::set_settings(&mut Payload, Settings) -> Result<()>`
- `set_settings` must also write every embedded copy, as the reference does: find the reference's settings writer (callers of `read_settings` / writes to bytes 13–15 in `editor_advanced.py` and `fefw_layer.py`) and port its rule for embedded saves. If the reference writes only the top-level Header, do the same and note that in the code.

- [ ] **Step 1: Write the failing tests:** `route_matches_oracle`, `settings_match_oracle`, `wallet_matches_oracle` for every fixture; `set_wallet_round_trip` (set gold to 123456 on `Auto`, `to_bytes`, re-read: gold is 123456, renown and karma unchanged, and the payload differs from the original only in those 4 bytes); `set_settings_round_trip` (change difficulty, re-read, header bytes 0x26/0x27 follow it).
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** → PASS, clippy clean.
- [ ] **Step 5: Commit** with message `Add player wallet, route and run settings`.

### Task 5: Units

**Files:**
- Create: `crates/fefw-save/src/units.rs`
- Test: `crates/fefw-save/tests/units.rs`

**Interfaces:**
- Consumes: `Payload`, `Tree` (Task 3).
- Produces:
  - `units::Item { id: u32, extra: Option<[u8; 8]>, magic: bool }` (tag `0x41` = plain 5 bytes, `0x61` = forged 13 bytes)
  - `units::Unit { start, end, flags: u16, person: u32, class: u32, level: u8, exp: u32, max_hp: u32, stats: [i16; 9], masteries: Vec<(u8, u16)>, classes: Vec<(u32, u8, u8)>, items: Vec<Item>, skill_lists: Vec<Vec<u32>>, growth_seed: Option<u32>, withdrawn: bool }` — field meanings and widths as the oracle reports them (port `SaveUnit.read`, `fefw_layer._record`, and withdrawn detection from `fefw_layer.find_units` → `unit_entries.pool_groups` kind 5)
  - `units::list(&Payload) -> Result<Vec<Unit>>` (party units in `UnitPool` order, then withdrawn ones)
  - `units::UnitEdit` enum: `Level(u8)`, `Exp(u32)`, `Stat(usize, i16)`, `Class(u32)`, `Classes(Vec<(u32,u8,u8)>)`, `Items(Vec<Item>)`, `SkillList(usize, Vec<u32>)`
  - `units::apply(&Payload, unit_start: usize, UnitEdit) -> Result<Vec<u8>>` — returns the new payload bytes; refuses withdrawn units with `Rejected("withdrawn units are read-only")`. In-place edits patch bytes; `Classes` uses `with_lists`, `Items` uses `with_items`, `SkillList` uses `with_skill_list`, all through `Tree::replace_content`.
- HP: no current HP is stored outside battle. `stats[0]` is HP gained; `max_hp` is the u32 at `+64` (the oracle's `max_hp`; its `hp` key is the same u16 and `u16_at_66` is 0). `Stat(0, v)` also moves `max_hp` by the same delta, so max HP stays base + HP gained.
- EXP: the stored value is a running total `(level − 1) × 100 + exp_in_level`. The engine stores and returns the raw value; `units::exp_in_level(&Unit) -> u32` and `units::raw_exp(level, in_level) -> u32` convert. Confirm the formula against the oracle (`exp_in_level` of each unit is 0–99).

- [ ] **Step 1: Write the failing tests:**
  - `units_match_oracle`: every field equals the oracle's unit (withdrawn as a set of starts) for every fixture.
  - `edit_level_and_stat`: on `Auto`, first party unit: set level 20 and Str (+1) to its value + 3; write, re-read; those change and every other unit is identical.
  - `edit_items_grows_record`: append a plain item (id of an item another unit carries) to the **last** party unit; write, re-read: the unit has the item, every other unit and the convoy and flag maps are unchanged (compare with `Task 6/7` readers once they exist; until then compare `blocks` count and other units).
  - `edit_skill_list_shrinks`: remove the last id of the first non-empty skill list; re-read.
  - `withdrawn_is_read_only`: if any fixture has a withdrawn unit, `apply` on it → `Err(Rejected)`; otherwise the test prints a skip note.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** → PASS, clippy clean.
- [ ] **Step 5: Commit** with message `Add unit reading and edits`.

### Task 6: Convoy

**Files:**
- Create: `crates/fefw-save/src/convoy.rs`
- Test: `crates/fefw-save/tests/convoy.rs`

**Interfaces:**
- Consumes: `Payload`, `Tree`, `units::Item`.
- Produces:
  - `convoy::Slot { qty: u16, item: Option<Item> }`
  - `convoy::Convoy { at: usize, slots: Vec<Slot> }`; `convoy::read(&Payload) -> Result<Option<Convoy>>` (port `convoy_at` + `convoy_read`: the first node inside `Transporter` that passes `is_convoy`)
  - `convoy::write(&Payload, &Convoy) -> Result<Vec<u8>>` (port `convoy_write`; a slot with `qty == 0` or no item is written as empty; quantity 0–65535)
  - The slot count is not fixed: it equals the game's item count, which mods change (this PC's `Auto` has 1333; some slots have no convoy at all). `write` refuses a slot list whose length differs from the convoy as read (`Rejected`). Detecting a damaged list needs item data and comes with plan 2.
- The engine does not decide which slot an item goes in; the caller passes the full slot list. Item-kind rules (own slot, per-copy items, materials) live in the app with the name tables.

- [ ] **Step 1: Write the failing tests:** `convoy_matches_oracle` (every fixture with a convoy); `convoy_set_quantity` (change one non-empty slot's qty, write, re-read: only that slot differs); `convoy_fill_empty_slot_grows` (put a plain item in an empty slot, write, re-read: slot count still 1329, units unchanged); `convoy_clear_slot_shrinks`; `convoy_rejects_resize`: writing one slot fewer than read is refused with `Rejected`.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** → PASS, clippy clean.
- [ ] **Step 5: Commit** with message `Add convoy reading and writing`.

### Task 7: Flags

**Files:**
- Create: `crates/fefw-save/src/flags.rs`
- Test: `crates/fefw-save/tests/flags.rs`

**Interfaces:**
- Consumes: `Payload`, `Tree`.
- Produces:
  - `flags::Flag { map: usize, hash: u32, offset: usize, wide: bool, value: i32 }`
  - `flags::FlagMap { index: usize, start: usize, flags: Vec<Flag> }`
  - `flags::maps(&Payload) -> Vec<FlagMap>` (port `_scan_flag_maps` over `GameUserData`)
  - `flags::set(&Payload, map: usize, hash: u32, value: i32) -> Result<Vec<u8>>` (port `flag_set`: 0–0x7FFFFFFF; in place when it fits; a compact flag set to ≥ 255 is promoted to `0xFF` + i32 through `replace_content`)
- Adding and removing flags is not in v1.

- [ ] **Step 1: Write the failing tests:** `flag_maps_match_oracle`; `set_compact_in_place` (pick a compact flag with value 0, set 1: payload length unchanged, re-read value 1); `set_promotes_to_wide` (set a compact flag to 300: payload grows by 4 bytes, tree re-reads, the map has the same flag count, the flag is wide with value 300, all other flags keep their values); `set_rejects_negative` (−1 → `Err`).
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** → PASS, clippy clean.
- [ ] **Step 5: Commit** with message `Add flag maps`.

### Task 8: Supports

**Files:**
- Create: `crates/fefw-save/src/supports.rs`
- Test: `crates/fefw-save/tests/supports.rs`

**Interfaces:**
- Consumes: `Payload`.
- Produces:
  - `supports::PointRow { pair: u32, points: u32, extra: u32, offset: usize }`
  - `supports::find_table(&Payload, known_pairs: &HashSet<u32>) -> Option<Vec<PointRow>>` (port `supports.find_table` incl. `ENTRY_SIZE` and the modulo-12 phase rule; scans `GameUserData` byte by byte; needs ≥ 64 hits)
  - `supports::set_points(&mut Payload, offset: usize, points: u32) -> Result<()>` (u32 at `offset + 4`, in place)
  - `supports::present_flags(&Payload) -> HashSet<u32>` (every u32 that follows a `0x01` byte; used to show recorded conversations)
  - `supports::LEVEL_POINTS: [u32; N]`, `level_of(points) -> u8`, `next_level_at(points) -> Option<u32>` (port the constants from `supports.py`)
- `known_pairs` comes from the name tables in the app (plan 2); tests take it from `support_known_hashes` in the oracle.

- [ ] **Step 1: Write the failing tests:** `support_table_matches_oracle` (rows equal the oracle's table for every fixture where it is non-null); `present_flags_count_matches_oracle`; `set_points_round_trip` (set the first row to 150, write, re-read the table: only that row changed); `levels` (boundary values of `LEVEL_POINTS`: `level_of(need-1)`, `level_of(need)`).
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** → PASS, clippy clean.
- [ ] **Step 5: Commit** with message `Add support points and conversation flags`.

### Task 9: Session: undo, verification, backups, safe writes

**Files:**
- Create: `crates/fefw-save/src/session.rs`, `crates/fefw-save/src/backup.rs`
- Test: `crates/fefw-save/tests/session.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `session::SlotKind` enum: `Auto`, `Route{lord}`, `Chapter{lord, part, chapter}`, `Part{lord, part}`, `Manual(u8)`, `Other` (parsed from the file name)
  - `session::Slot { name: String, path: PathBuf, kind: SlotKind, file: SlotFile, payload: Payload, disk: DiskStamp, dirty: bool }` where `DiskStamp { len: u64, modified: SystemTime }`
  - `session::Session::open(dir: &Path) -> Result<Session>` (loads every slot file except `*.bak*`, `Global`, folders; slots that fail to read are listed in `Session::errors` with their message, not fatal)
  - `Session::slots(&self) -> &[Slot]`
  - `Session::edit(&mut self, slot: usize, label: &str, f: impl FnOnce(&Payload) -> Result<(Vec<u8>, Expect)>) -> Result<()>` — runs the edit, re-parses the result with `Payload::parse` and `Tree::read`, checks `Expect`, and only then replaces the payload, pushes `(slot, old bytes, label)` onto the undo stack and clears redo
  - `session::Expect` = a list of checks the edit declares: `UnitCount(usize)`, `FlagCount{map, count}`, `Value{what: &'static str, read: fn(&Payload)->Option<i64>, want: i64}` (a `Vec<Check>`; edits in Tasks 4–8 are wrapped by small helpers in `session.rs` such as `edit_wallet`, `edit_unit`, `edit_convoy`, `edit_flag`, `edit_support`, each building its own `Expect`)
  - `Session::undo(&mut self) -> Option<String>` / `redo` (returns the label); one history across all slots
  - `Session::changed_on_disk(&self) -> Vec<usize>` (stamp differs); `Session::reload_unedited(&mut self) -> Result<Vec<usize>>`
  - `Session::save(&mut self, overwrite_newer: bool) -> Result<SaveReport>` — for each dirty slot: if its disk stamp changed and `overwrite_newer` is false → `Err(Rejected)` naming the slots; else build `to_bytes`, verify with `SlotFile::read` + `Payload::parse` + `Tree::read`, make the backup, write to `<name>.tmp` in the same folder, rename over the slot, update the stamp, clear `dirty`. `SaveReport { saved: Vec<(String, Option<String>)> }` (slot, backup file name)
  - `backup::make(dir, name) -> Result<Option<String>>`: if `<name>.bak` doesn't exist, copy the current file to `<name>.bak`; else copy it to `<name>.bak<N>` where N = highest existing number + 1 (start at 1); then delete numbered backups beyond the 9 newest (by number). `.bak` is never deleted.
- Undo/redo apply to the in-memory payload only and mark the slot dirty (or clean again when it returns to the loaded bytes).

- [ ] **Step 1: Write the failing tests** (each copies fixtures into a `tempfile::TempDir` first):
  - `open_lists_slots`: 15 slots, kinds parsed (`Chapter_Kai_1_9` → `Chapter{lord:"Kai", part:1, chapter:9}`).
  - `edit_undo_redo`: set gold, undo → original bytes and clean, redo → gold set and dirty.
  - `bad_edit_is_refused`: an edit closure that returns a truncated payload → `Err`, payload and undo stack unchanged.
  - `expect_mismatch_is_refused`: an edit that sets gold but declares `Value{want: other}` → `Err(Rejected)`.
  - `save_writes_and_backs_up`: edit gold on `Auto`, save → `Auto.bak` created with the original bytes; save again after another edit → `Auto.bak1`; re-open the folder → gold is the new value.
  - `backup_rotation`: with `.bak` and `.bak1`…`.bak9` present, one more save creates `.bak10` and deletes `.bak1`; `.bak` stays.
  - `refuses_newer_disk_file`: edit, then rewrite the slot file on disk (touch with new content), `save(false)` → `Err(Rejected)`, file unchanged; `save(true)` writes.
  - `no_tmp_left_behind`: after a save, no `*.tmp` remains.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** `cargo test -p fefw-save` (all tasks) → PASS; clippy clean.
- [ ] **Step 5: Update** `notes/status.md` (plan 1 done, plan 2 next) and commit with message `Add session with undo, verification and safe saves`.
