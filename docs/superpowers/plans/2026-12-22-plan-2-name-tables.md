# Plan 2: Name Tables (`fefw-data`) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tested Rust library that turns save ids into English names (units, classes, items, skills/arts, flags, support pairs), built from the user's base romfs plus the data mods' JSON patches, cached on disk, and never failing a lookup.

**Architecture:** `crates/fefw-data` reads the base `GameData/*.bin` tables and `Msg/<lang>/*.msbt.zst` message files into a `RawData` model (rows by key string, messages by label), lets a separate mod module apply every data mod's JSON patch to that model, then resolves it into `NameTables` keyed by `id_hash(key)`. `Names` wraps the tables (or nothing, in ids-only mode), loads them from one cache file keyed by the inputs, and answers every lookup with a `Label`. No UI.

**Tech Stack:** Rust 1.99 (edition 2024); `fefw-save` (path dependency, for `hash::id_hash` / `hash::fnv1_64`); `zstd =0.13.6`, `serde =1.0.230` (derive), `serde_json =1.0.157`, `thiserror =2.0.21`; dev: `tempfile =3.27.0`. Exact pins (`=x.y.z`), the versions already in `Cargo.lock`. No ini, path or binary-format crates: the few lines needed are written here.

**Spec:** `docs/superpowers/specs/2026-12-20-fefw-save-editor-design.md` (section "Name tables (fefw-data)", revised 2026-12-22 for mods)

This is plan 2 of 3. Plan 1 (save engine) is merged. Plan 3: the gpui app, written once this one is done.

## Global Constraints

- **The repo is public.** No dump data, generated tables, message text, mod names or mod text go into tracked files, test expectations, commit messages or code comments. Tests assert structure (counts within ranges, round-trips, that well-known ids resolve to a non-empty name), never a game or mod string's English text. Mod fixtures are tiny synthetic JSON written inline in the test.
- Mods are described generically ("data mods") everywhere in code, docs and tests; never by name.
- The user's recomp folder `S:\Recomps\Fire Emblem Fortune's Weave` is read-only: the library only opens files there for reading.
- Reference clone (read-only, study only): `<scratchpad>/ref` (sources at the repo root). Never copy its code or JSON tables; never run it.
- Ids are `fefw_save::hash::id_hash(key)` = low 32 bits of `fnv1_64(utf8 key)`, for units, classes, items, skills and flag names alike.
- Lookups never fail: an unknown id is `unknown 0x` + 8 uppercase hex digits (`unknown 0x00C0FFEE`).
- No dump found → ids-only mode: every lookup returns the unknown label, nothing panics, the reason is kept for the app's banner.
- Behaviour the reference marks as inferred stays marked as inferred (`Label::inferred`, `ItemInfo::own_slot_inferred`, `PointOrder::Unknown`).
- Nothing panics on malformed input: no `unwrap`/unchecked indexing in non-test code; every offset is bounds-checked.
- Cache: one file `%APPDATA%\fefw-save-editor\names-<16 hex>.bin`, the hash taken over the inputs; `names-*.bin` is already git-ignored.
- Dump tests find the dump through `FEFW_INI` (path to `fefw.ini`) or `FEFW_ROMFS` (path to the romfs), else `S:\Recomps\Fire Emblem Fortune's Weave\fefw.ini` if it exists; otherwise they print `skip: no dump (set FEFW_INI)` and pass.
- Out of scope: the convoy slot count (1333 vs 1329), item-list damage detection, generic-soldier glossaries, the bond CSV, mod DLL content.

## Review Focus

1. **Malformed or truncated table / msbt:** every prefix of a valid file and a file with a bad pointer give `Err` or fewer rows, never a panic or an out-of-range read (Task 2, 3).
2. **Mod JSON with unknown ops or missing keys:** the row is skipped, a warning names the file and op, every other patch in that file still applies (Task 5).
3. **Id-hash collision between a base key and a mod key:** the base entry is kept, the collision is listed in the build report, no entry is silently replaced (Task 5).
4. **Cache invalidation when a mod file changes:** changing a mod JSON (size or mtime) gives a new cache key and a rebuild; a corrupt cache file is rebuilt, not trusted (Task 8).
5. **No dump / half a dump:** a romfs without `Msg/` or without one table still builds what it can (keys without English names) and reports what was missing; no romfs at all gives ids-only mode (Task 4, 8).

---

### Task 1: Crate, sources and test harness

**Files:**
- Create: `crates/fefw-data/Cargo.toml`, `crates/fefw-data/src/lib.rs`, `crates/fefw-data/src/error.rs`, `crates/fefw-data/src/sources.rs`
- Test: `crates/fefw-data/tests/sources.rs`, `crates/fefw-data/tests/common/mod.rs`

**Interfaces:**
- Produces:
  - `error::DataError` (thiserror): `Io { path: PathBuf, source: std::io::Error }`, `Malformed { what: String, detail: String }`, `Missing(String)`; `pub type Result<T> = std::result::Result<T, DataError>`
  - `sources::Sources { romfs: PathBuf, mods: Option<PathBuf> }`
  - `Sources::from_ini(path: &Path) -> Result<Sources>`: reads the `[fs]` section's `romfs` and `mods` keys (lines `key = value`, `#`/`;` comments, values trimmed, forward or back slashes; relative paths resolved against the ini's folder). `romfs` missing → `Err(Missing)`.
  - `Sources::find() -> Option<Sources>`: `FEFW_INI` env → `from_ini`; else `FEFW_ROMFS` env → `Sources { romfs, mods: None }`; else the default ini path above if it exists. Returns `None` if the romfs folder has no `GameData` subfolder.
  - `sources::default_cache_dir() -> Option<PathBuf>` = `%APPDATA%\fefw-save-editor`
  - `tests/common::dump() -> Option<Sources>` (calls `Sources::find`, prints the skip note on `None`)

- [ ] **Step 1: Crate manifest.** Add `crates/fefw-data/Cargo.toml` with the exact pins from the Tech Stack line and `fefw-save = { path = "../fefw-save" }`. The workspace already globs `crates/*`.
- [ ] **Step 2: Write the failing tests** in `tests/sources.rs` (temp dirs only, no dump needed):
  - `ini_reads_fs_section`: an ini with `[fefw]` noise, `[fs]` with `romfs = C:/x/romfs`, `mods = C:/x/mods`, a `; comment` → those two paths.
  - `ini_relative_paths`: `romfs = dump/romfs` resolves under the ini's folder.
  - `ini_without_romfs`: → `Err(Missing)`.
  - `find_honours_env`: with `FEFW_ROMFS` set to a temp dir holding an empty `GameData/` → `Some`, `mods == None`; with a dir lacking `GameData/` → `None`. (Set and restore the variables inside one test function, so parallel tests never see each other's environment.)
- [ ] **Step 3: Run** `cargo test -p fefw-data --test sources` → FAIL.
- [ ] **Step 4: Implement** `error.rs`, `sources.rs`, `lib.rs` (module list), `tests/common/mod.rs`.
- [ ] **Step 5: Run** → PASS; `cargo clippy -p fefw-data -- -D warnings` clean.
- [ ] **Step 6: Commit** `Cargo.lock crates/fefw-data` with message `Add fefw-data crate and dump discovery`.

### Task 2: GameData table reader

**Files:**
- Create: `crates/fefw-data/src/table.rs`
- Test: `crates/fefw-data/tests/table.rs`, `crates/fefw-data/tests/common/mod.rs` (add `tiny_table`)

**Interfaces:**
- Produces:
  - `table::Field { name: String, ty: String, size: usize, offset: usize }`
  - `table::Table { fields: Vec<Field>, record_size: usize, rows: Vec<Row> }`, `table::Row { key: String, index: u16, at: usize }`
  - `Table::read(bytes: &[u8]) -> Result<Table>` (first sheet only)
  - `Table::field_index(&self, name: &str) -> Option<usize>`
  - `Table::str_field(&self, bytes: &[u8], row: &Row, field: &str) -> Option<String>`; `Table::int_field(&self, bytes: &[u8], row: &Row, field: &str) -> Option<i64>` (sizes 1, 2, 4, 8; signed when `ty` starts with `s`/`i`, else unsigned)
  - `tests/common::tiny_table(fields: &[(&str, &str, usize)], rows: &[(&str, Vec<u8>)]) -> Vec<u8>`: writes a minimal valid table in the format below (test helper; also used by Task 4 and 5 tests)
- Format (from the survey; confirm against `Item.bin` while writing the test): 32-byte file header; field descriptors from offset 32, 32 bytes each: u64 name ptr `+0`, u64 type ptr `+8`, i32 size `+24`, i32 offset `+28`; the list ends at the first descriptor whose name or type ptr is 0 or whose size is not in `1..=4096`. Records follow: size = `(max(offset+size) + 7) & !7`; record = u64 `0` at `+0`, u64 key ptr `+8`, u16 row index `+16`; rows continue while the leading u64 is 0 and the index equals the row count so far. Pointers are relative to offset 32 and point at NUL-terminated UTF-8. String field type name: confirm in Step 1 (expected `str`); a field whose type is a string holds a u64 pointer.

- [ ] **Step 1: Write the failing tests:**
  - `tiny_table_round_trip`: `Table::read(tiny_table(...))` gives the declared fields and rows, `str_field`/`int_field` return the written values (key `IID_A`, a `名前` string field, a u8 field).
  - `truncation_never_panics`: for every prefix length `0..=len` of a tiny table, `Table::read` returns `Err` or `Ok` with `rows.len() <=` the full count.
  - `bad_pointer_is_rejected`: a key pointer past the end → `str_field` is `None` / `read` is `Err`; a string without NUL before EOF → `None`.
  - `reads_dump_tables` (dump, skip otherwise): `Item.bin` 1300–1500 rows and has fields `名前`, `種類`, `耐久`, `用途`; `Person.bin` 2800–3100 (with `Person_P*` if present, as the survey counts keys); `Job.bin` 120–160; `Skill.bin` 2800–2950; `Reliance.bin` 60–90. Every row key is non-empty and starts with the table's prefix (`IID_`, `PID_`/`DN_`, `JID_`, `SID_`, `RID_`) for at least 95% of rows.
  - `dump_truncation_never_panics` (dump): `Item.bin` cut at 64, 1000, half and len−1 bytes → no panic.
- [ ] **Step 2: Run** `cargo test -p fefw-data --test table` → FAIL.
- [ ] **Step 3: Implement** `table.rs` with bounds-checked reads.
- [ ] **Step 4: Run** → PASS; clippy clean.
- [ ] **Step 5: Commit** with message `Add GameData table reader`.

### Task 3: Message (MSBT) reader

**Files:**
- Create: `crates/fefw-data/src/msbt.rs`
- Test: `crates/fefw-data/tests/msbt.rs`, `crates/fefw-data/tests/common/mod.rs` (add `tiny_msbt`)

**Interfaces:**
- Produces:
  - `msbt::read(bytes: &[u8]) -> Result<HashMap<String, String>>` (label → text, tags stripped)
  - `msbt::read_file(path: &Path) -> Result<HashMap<String, String>>` (decompresses `.zst` with `zstd`, cap 64 MiB decompressed)
  - `msbt::strip_tags(units: &[u16]) -> String`
  - `msbt::english_dir(msg: &Path) -> Option<PathBuf>` (`EUen`, else `USen`)
  - `tests/common::tiny_msbt(entries: &[(&str, &str)]) -> Vec<u8>`
- Format: magic `MsgStdBn` at 0; `0x0C..0x0E == FF FE` → UTF-16LE (else UTF-8); sections from offset `0x20`, each a 16-byte header (4-byte magic, u32 body size, 8 padding) followed by the body padded to 16. **Walk the sections by their sizes** (do not search for the magic). `LBL1` body: u32 bucket count, then per bucket u32 label count + u32 offset (from body start); each label is u8 length, ASCII name, u32 text index. `TXT2` body: u32 count, then u32 offsets (from body start); text `k` runs to offset `k+1` (last one to the body size), cut at the first NUL after tag stripping. Tags: `0x0E` + group + type + byte-size, then size/2 units of parameters (skipped); `0x0F` + group + type (skipped). Labels with an index ≥ count are dropped.

- [ ] **Step 1: Write the failing tests:**
  - `tiny_msbt_round_trip`: two labels, one text containing a `0x0E` tag with 2 parameter units and a `0x0F` closer → both texts back, tags removed, the text around a leading tag kept.
  - `truncation_never_panics`: every prefix of a tiny msbt → `Err` or a map no larger than the full one.
  - `bad_offsets`: a bucket offset past the body, a text offset past the body, a label index past the count → no panic, bad entries dropped.
  - `not_msbt`: `b"hello"` and an empty slice → `Err(Malformed)`.
  - `reads_dump_messages` (dump): `english_dir` finds a folder; `Item.msbt.zst` 1900–2200 labels, `Job` 200–270, `Skill` 2000–2400, `Person` 500–700; at least 95% of texts are non-empty.
- [ ] **Step 2: Run** `cargo test -p fefw-data --test msbt` → FAIL.
- [ ] **Step 3: Implement** `msbt.rs`.
- [ ] **Step 4: Run** → PASS; clippy clean.
- [ ] **Step 5: Commit** with message `Add MSBT message reader`.

### Task 4: Raw model, base build and the name tables

**Files:**
- Create: `crates/fefw-data/src/raw.rs`, `crates/fefw-data/src/base.rs`, `crates/fefw-data/src/tables.rs`
- Test: `crates/fefw-data/tests/base.rs`

**Interfaces:**
- Consumes: `Table`, `msbt` (Task 2, 3), `fefw_save::hash::id_hash`.
- Produces:
  - `raw::Kind` enum: `Unit`, `Class`, `Item`, `Skill` (with `table_stem()` → `Person`, `Job`, `Item`, `Skill` and `msg_stem()` the same names)
  - `raw::Value` enum: `Int(i64)`, `Str(String)` (serde)
  - `raw::RawRow { key: String, label: Option<String>, fields: BTreeMap<String, Value> }` — only the whitelisted fields: Unit `兵種`; Item `種類`, `耐久`, `用途`; Class/Skill none. `label` is the `名前` column.
  - `raw::RawData { rows: BTreeMap<Kind, Vec<RawRow>>, field_names: BTreeMap<Kind, Vec<String>>, messages: BTreeMap<Kind, HashMap<String, String>>, strings: BTreeSet<String>, report: BuildReport }` — `field_names` is each base table's field list in order (mods address columns by index); `strings` feeds Task 6.
  - `raw::RawData::upsert(&mut self, kind, row: RawRow)`: a row with the same key replaces fields that the new row sets and keeps the rest.
  - `base::read_base(romfs: &Path) -> RawData`: tables `<stem>.bin` then `<stem>_P0.bin`, `<stem>_P1.bin` if present (later files upsert); messages from `Msg/<english_dir>/<stem>.msbt.zst`. A missing or unreadable file is a `report.warnings` line, not an error.
  - `tables::Label { text: String, key: Option<String>, known: bool, inferred: bool }`
  - `tables::Entry { key: String, name: Option<String>, inferred: bool }` (serde)
  - `tables::ItemInfo { kind: u8, uses: u8, usage: u8, forge: u8, own_slot: bool, own_slot_inferred: bool }` (serde; `own_slot_inferred` is always `true`: the rule comes from observed convoys, not game data)
  - `tables::BuildReport { warnings: Vec<String>, collisions: Vec<Collision>, mod_files: usize }`, `tables::Collision { id: u32, kept: String, dropped: String }` (serde)
  - `tables::NameTables { units, classes, items, skills, flags: HashMap<u32, Entry>, item_info: HashMap<u32, ItemInfo>, supports: SupportNames, report: BuildReport }` (serde; `SupportNames` comes from Task 7 — until then a `Default` placeholder struct in `tables.rs` that Task 7 moves to `supports.rs`)
  - `tables::resolve(raw: RawData) -> NameTables`
- Resolve rules:
  - Id = `id_hash(key)`. Inside one category, a second key with the same id but a different string is a `Collision { kept: first, dropped: second }`; the first stays. Rows are visited base first, then in the order mods appended them.
  - Name = `messages[kind][label]` when the label and text exist and are non-empty.
  - Units without a name whose key starts with `PID_SC` or `DN_` or contains `兵` are generic: name = `<class name> (generic)` from `兵種` (a JID key → the class's resolved name), `inferred: true`. If the class has no name either, `name: None`.
  - Items: forge level = the fullwidth suffix `＋N` (`U+FF0B` + fullwidth digit `１`–`９`) of the key, else 0; a forged item with no own name takes the base key's name (key without the suffix); the displayed name adds ` +N`. `own_slot` = `uses >= 2 || kind <= 7 || (kind == 13 && usage == 26)`.
  - `Label` for an entry: `text` = name, else the key; `known: true`; `inferred` from the entry. Unknown id: `text = format!("unknown 0x{id:08X}")`, `key: None`, `known: false`.

- [ ] **Step 1: Write the failing tests** (synthetic first, then dump):
  - `resolve_names_and_fallbacks`: a `RawData` built in the test: an item with label + message → that text; an item with a label but no message → its key; a forged `IID_X＋３` without a name → base name + ` +3`, `forge == 3`.
  - `generic_unit_gets_class_label`: a `PID_SC01_02_x` row with `兵種 = JID_Y` and class `JID_Y` named `Lancer` → `Lancer (generic)`, `inferred: true`.
  - `collision_inside_category`: two keys with the same id cannot be written by hand, so add the brute-force helper to `tests/common` (Task 5 reuses it): `colliding_keys(prefix) -> (String, String)` searching `prefix{n}` for `n` up to 2,000,000 with a `HashMap<u32, String>` (expect a hit near 80k). First key kept, `report.collisions.len() == 1`.
  - `own_slot_rule`: the four boundary cases (`uses` 1 vs 2, `kind` 7 vs 8, shield 13/26).
  - `missing_parts_still_build`: a temp romfs with only a `tiny_table` `GameData/Item.bin` and no `Msg/` → items present by key, `warnings` mentions `Msg` and the missing tables.
  - `base_build_from_dump` (dump): `read_base` + `resolve`: items 1300–1500 (all three item files), units 2800–3100, classes 120–160, skills 2800–2950; at least 90% of classes and skills have `name.is_some()`; at least 400 items have `forge > 0`; `id_hash("PID_イシュマール")` (the key plan 1 already uses) is a unit with a non-empty ASCII name; no assertion on the text itself.
- [ ] **Step 2: Run** `cargo test -p fefw-data --test base` → FAIL.
- [ ] **Step 3: Implement** `raw.rs`, `base.rs`, `tables.rs`.
- [ ] **Step 4: Run** → PASS; clippy clean. Time `base_build_from_dump` in release: well under 2 s, else profile the msbt and table reads.
- [ ] **Step 5: Commit** with message `Build name tables from the base romfs`.

### Task 5: Data-mod JSON patch reader

**Files:**
- Create: `crates/fefw-data/src/mods.rs`
- Test: `crates/fefw-data/tests/mods.rs`

**Interfaces:**
- Consumes: `RawData`, `RawRow`, `Kind`, `Value` (Task 4).
- Produces:
  - `mods::find_patch_files(mods: &Path) -> Vec<PathBuf>`: every `<mods>/*/romfs/GameData/Classes/*.json`, sorted by full path (mod folder name, then file name).
  - `mods::apply_file(raw: &mut RawData, path: &Path) -> Result<()>`: parses one file (UTF-8, optional BOM) and applies it; `Err` only when the file is not JSON or not an object (the caller turns that into a warning and goes on).
  - `mods::apply_all(raw: &mut RawData, mods: &Path)`: runs `apply_file` on every file, adds a warning per failed file, sets `report.mod_files`.
- Format (all keys optional; anything else in the file is ignored):
  - `table_patches`: `{ "/GameData/<Stem>.bin": [ { op, sheet, sheet_name, key, clone_from, columns: { "<field index>": value } } ] }`. Only stems `Person`, `Job`, `Item`, `Skill` (and their `_P0`/`_P1`) matter; other tables are skipped silently. Columns map to names through `raw.field_names[kind]`; only whitelisted fields and `名前` (→ `label`) are kept; a string value is `Str`, a number `Int`.
  - Ops: `UPSERT_KEYED_ROW` (row by `key`; with `clone_from`, start from that key's current row), `PATCH_EXISTING_ROW` (only if `key` exists; else a warning), `SET_GROUP_ROWS` / `INSERT_GROUP_ROW` / `APPEND_GROUP_ROWS` (rows with a `key` are upserted, keyless rows skipped). Only sheet 0 (or a missing `sheet`) is used; other sheets are skipped. Any other op, or a row missing `op` or `key` where the op needs one → warning `"<file>: skipped <op or 'row'> (<reason>)"`, next row.
  - `msbt_patches`: `{ "<Stem>": { "labels": { "<LABEL>": { "text": { "EUen": "...", "USen": "..." } } } } }` → `messages[kind][LABEL]` = `EUen`, else `USen`; stems outside the four kinds skipped.
  - `custom_skills`: `[ { key, name_id, localization: { "<lang>": { name } } } ]` → upsert a Skill row (`label = name_id`), and if `localization.EUen.name` / `USen.name` exists, set `messages[Skill][name_id]` to it.
  - `classes`: `[ { key, name_id } ]` → upsert a Class row with `label = name_id`.
  - Before writing the parser, open one real patch file locally to confirm the group-op shape and the `columns` value types; record nothing from it in the repo.

- [ ] **Step 1: Write the failing tests** (every JSON written inline, synthetic keys like `IID_TEST_A`):
  - `upsert_adds_item_with_inline_text`: base `RawData` from `tiny_table` (Item with `名前` at field 0) + JSON upserting `IID_TEST_A` with `columns {"0": "MIID_TEST_A"}` and `msbt_patches.Item.labels.MIID_TEST_A.text.EUen = "Test Blade"` → resolved item named `Test Blade`.
  - `clone_from_and_patch`: `clone_from` copies the base row's fields; `PATCH_EXISTING_ROW` on a present key changes one field; on an absent key → warning, no row added.
  - `custom_skill_and_class`: a `custom_skills` entry and a `classes` entry resolve to named skill and class.
  - `unknown_op_is_skipped`: a file with `{"op": "EXPLODE"}`, a row without `key`, and one valid upsert → the valid row is applied, 2 warnings naming the file.
  - `missing_sections_and_bad_json`: `{}` → no change, no warning; `[1,2]` and `not json` → one warning each from `apply_all`, other files still applied.
  - `base_mod_collision`: with `colliding_keys("IID_C")` → base row key A, mod upsert key B → item id holds A, `report.collisions == [Collision{kept: A, dropped: B, ..}]`.
  - `same_key_overrides`: a mod upsert of an existing base key changes its label: no collision reported.
  - `mods_from_dump` (dump with `mods` set, skip otherwise): `find_patch_files` ≥ 1; build with mods has at least as many units/items/skills as base only; every warning starts with a file path; nothing printed but counts.
- [ ] **Step 2: Run** `cargo test -p fefw-data --test mods` → FAIL.
- [ ] **Step 3: Implement** `mods.rs` (`serde_json::Value` walking; no typed structs needed for optional, loose input).
- [ ] **Step 4: Run** → PASS; clippy clean.
- [ ] **Step 5: Commit** with message `Apply data-mod JSON patches to the name tables`.

### Task 6: Flag names

**Files:**
- Create: `crates/fefw-data/src/flags.rs`
- Modify: `crates/fefw-data/src/base.rs` (collect `strings`), `crates/fefw-data/src/tables.rs` (call `flags::build` in `resolve`)
- Test: `crates/fefw-data/tests/flags.rs`

**Interfaces:**
- Consumes: `RawData`, resolved unit entries (Task 4).
- Produces:
  - `flags::harvest(bytes: &[u8], out: &mut BTreeSet<String>)`: splits on NUL; keeps runs of 3–80 bytes that are valid UTF-8, printable, contain no whitespace, and either match `^[A-Za-z_][A-Za-z0-9_]{2,63}$` or contain `_` and do not start with a digit. `base::read_base` runs it over every `GameData/*.bin`.
  - `flags::build(raw: &RawData, units: &HashMap<u32, Entry>, supports: &SupportNames) -> HashMap<u32, Entry>`:
    - every harvested string → `Entry { key: s, name: None }`;
    - for every unit key `PID_<x>` (base and mods): `加入_<x>` → `Recruited: <unit name or x>`, `面識_<x>` → `Met: <unit name or x>`;
    - every support conversation flag from `SupportNames` (Task 7) → `Support <A> – <B> (<rank>)`;
    - every row key of every kind is also a flag-name candidate (no name).
    - Collisions inside flags follow Task 4's rule (first kept, reported). Specific names (recruited, met, support) are inserted before harvested strings so they win.
- Flag ids use `id_hash` like every other id (the reference's docstring says `fnv1_32`, its code uses `id_hash`; follow the code, and check it with the dump test below).

- [ ] **Step 1: Write the failing tests:**
  - `harvest_rules`: from `b"\0ab\0abc\0has space\0x_日本\01abc\0ok_name\0"` → `{"abc", "x_日本", "ok_name"}` (`ab` too short, `has space` has whitespace, `1abc` starts with a digit and has no `_`).
  - `recruited_and_met`: unit `PID_TEST` named `Tester` → flags `id_hash("加入_TEST")` = `Recruited: Tester`, `id_hash("面識_TEST")` = `Met: Tester`.
  - `flags_from_dump` (dump): 40,000–70,000 flag names; and, if `fixtures/slots/` has slots, for `Auto` at least 50% of the hashes in `fefw_save::flags::maps` resolve to a known flag (proves the hash function; prints the rate).
- [ ] **Step 2: Run** `cargo test -p fefw-data --test flags` → FAIL.
- [ ] **Step 3: Implement.** (The slot check reads `fixtures/slots/Auto` through `fefw_save`; no change to `fefw-save`.)
- [ ] **Step 4: Run** → PASS; clippy clean.
- [ ] **Step 5: Commit** with message `Add flag names`.

### Task 7: Support pairs

**Files:**
- Create: `crates/fefw-data/src/supports.rs` (moves the `SupportNames` placeholder here)
- Modify: `crates/fefw-data/src/tables.rs`
- Test: `crates/fefw-data/tests/supports.rs`

**Interfaces:**
- Consumes: `Table` (Reliance.bin), `RawData::strings`, resolved units.
- Produces:
  - `supports::SupportPair { a: String, b: String, a_name: Option<String>, b_name: Option<String>, flags: Vec<(char, u32)>, inferred: bool }` (rank letter, flag id) (serde)
  - `supports::PointOrder` enum (serde): `Derived { pairs: HashMap<u32, (String, String)> }` (point-table pair hash → the two characters) or `Unknown`
  - `supports::SupportNames { pairs: Vec<SupportPair>, points: PointOrder }` (serde, `Default` = no pairs, `Unknown`)
  - `SupportNames::known_point_pairs(&self) -> HashSet<u32>` (empty when `Unknown`; this is the `known_pairs` argument of `fefw_save::supports::find_table`)
  - `supports::build(romfs: &Path, raw: &RawData, units: &HashMap<u32, Entry>) -> SupportNames`
- Pairs: the conversation flag pattern is `支援会話_<A>_<B>_<rank>` (rank `C`, `B`, `A`, `S`). Source order:
  1. harvested strings matching the pattern (A, B, rank parsed; pairs grouped) → `inferred: false`;
  2. if fewer than 50 pairs come out of (1): the characters of `Reliance.bin` (key minus `RID_`), every unordered pair in both name orders and every rank as candidate flag names → `inferred: true` (the pair list is then a superset; the app shows a pair only when a save has one of its flags).
  - Names: `<A>`/`<B>` → the unit `PID_<A>`'s resolved name when it exists.
- Point order: plan 1 found that the point-table pair hashes have no known formula (the reference ships them from a community table). Step 1 probes once; if nothing qualifies, `points = Unknown`, and the app must show support points as unknown/inferred (the conversation flags still work).

- [ ] **Step 1: Probe (one run, output to the console only, nothing saved in the repo):** add an `#[ignore]` test `probe_support_sources` that prints: Reliance field names/types and row count; how many harvested strings match the pattern; for every `fixtures/oracle/*.json`, the share of its `support_known_hashes` that (a) appear as u32 values in any `GameData/*.bin` (per file), and (b) equal `id_hash` or `fnv1_32` of `<A>_<B>`, `<B>_<A>`, `RID_<A>_RID_<B>` and both orders, for Reliance characters A, B. Run `cargo test -p fefw-data --test supports probe -- --ignored --nocapture`. Decision: a source that covers ≥ 95% of the known hashes in every fixture becomes `PointOrder::Derived` (implement just that source); otherwise `Unknown`. Write the outcome (source or "none found", no data) in `notes/status.md`.
- [ ] **Step 2: Write the failing tests:**
  - `pairs_from_flag_strings`: a `RawData` whose `strings` holds `支援会話_甲_乙_C` and `支援会話_甲_乙_B` and unit `PID_甲` named `Ko` → one pair, `a_name == Some("Ko")`, flags for C and B with the right `id_hash`es, `inferred: false`.
  - `fallback_is_inferred`: no pattern strings, a `tiny_table` Reliance with 3 characters → 3 pairs × 2 orders, `inferred: true`.
  - `unknown_points_give_empty_known_set`: `PointOrder::Unknown` → `known_point_pairs().is_empty()`.
  - `supports_from_dump` (dump): pairs 150–400; when `fixtures/slots/Auto` exists, at least one support flag id is among `fefw_save::supports::present_flags`. If `Derived`: `find_table(Auto, known_point_pairs())` is `Some`.
- [ ] **Step 3: Run** `cargo test -p fefw-data --test supports` → FAIL.
- [ ] **Step 4: Implement**, then wire `supports::build` into the build before `flags::build`.
- [ ] **Step 5: Run** `cargo test -p fefw-data` → PASS; clippy clean.
- [ ] **Step 6: Commit** `crates/fefw-data notes/status.md` with message `Add support pairs`.

### Task 8: Cache and the `Names` front door

**Files:**
- Create: `crates/fefw-data/src/cache.rs`, `crates/fefw-data/src/names.rs`
- Test: `crates/fefw-data/tests/cache.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `cache::FORMAT: u32 = 1` (bump when `NameTables` changes shape)
  - `cache::input_key(src: &Sources) -> Result<u64>`: `fnv1_64` over a text listing `FORMAT`, the romfs path, then for each file read by the build (`GameData/*.bin`, the four English `.msbt.zst`, every mod patch file) its path relative to its root, size and mtime (nanoseconds since the epoch), sorted by path. A missing file is listed as `missing`.
  - `cache::path(dir: &Path, key: u64) -> PathBuf` = `dir/names-{key:016x}.bin`
  - `cache::store(dir: &Path, key: u64, t: &NameTables) -> Result<()>`: zstd (level 3) of JSON `{format, key, tables}`; write `.tmp` then rename; then delete every other `names-*.bin` in `dir`.
  - `cache::load(dir: &Path, key: u64) -> Option<NameTables>`: `None` on missing file, bad zstd, bad JSON, or a `format`/`key` mismatch (corrupt cache = rebuild).
  - `names::Origin` enum: `Cache`, `Built`, `IdsOnly(String)` (reason for the banner)
  - `names::Category` enum: `Unit`, `Class`, `Item`, `Skill`, `Flag`
  - `names::Names { tables: Option<NameTables>, origin: Origin }`:
    - `Names::ids_only(reason: &str) -> Names`
    - `Names::build(src: &Sources) -> NameTables` (`read_base` → `apply_all` if `mods` → `resolve`)
    - `Names::load_or_build(src: Option<&Sources>, cache_dir: Option<&Path>) -> Names`: no sources → `IdsOnly("no dump found")`; romfs without `GameData` → `IdsOnly`; cache hit → `Cache`; else build, store (a store failure becomes a report warning), `Built`. Never panics, never returns `Err`.
    - `Names::rebuild(src: &Sources, cache_dir: Option<&Path>) -> Names` (skips the cache read)
    - `label(&self, cat: Category, id: u32) -> Label`; shorthands `unit`, `class`, `item`, `skill`, `flag`
    - `all(&self, cat: Category) -> Vec<(u32, Label)>` sorted by label text (for pickers)
    - `item_info(&self, id: u32) -> Option<&ItemInfo>`; `supports(&self) -> &SupportNames` (a static default in ids-only mode); `count(&self) -> usize` (all categories); `report(&self) -> Option<&BuildReport>`
  - Re-export `Names`, `Label`, `Category`, `Origin`, `Sources`, `ItemInfo`, `SupportNames`, `PointOrder` from `lib.rs`.

- [ ] **Step 1: Write the failing tests** (temp dirs; synthetic romfs from `tiny_table`/`tiny_msbt`):
  - `ids_only_never_fails`: `Names::load_or_build(None, None)` → `IdsOnly`, `unit(0x00C0FFEE).text == "unknown 0x00C0FFEE"`, `known == false`, `count() == 0`, `all(Item)` empty.
  - `store_load_round_trip`: build a synthetic romfs, `store`, `load` with the same key → equal tables; with another key → `None`.
  - `corrupt_cache_is_rebuilt`: overwrite the cache file with garbage, then with a valid file of another `format` → `load` `None`, `load_or_build` gives `Built` and rewrites a valid file.
  - `mod_change_invalidates`: synthetic romfs + mods dir with one patch file → key K1; rewrite the patch with one more row (size changes) → K2 ≠ K1; restore the size but `File::set_modified` a later time → K3 ∉ {K1, K2}; add a second patch file → new key; `load_or_build` after each change reports `Built` and the new row is present; the old `names-*.bin` is gone.
  - `dump_change_invalidates`: touching (set_modified) the synthetic `GameData/Item.bin` → new key.
  - `second_load_hits_cache` (dump, cache dir = temp): first `load_or_build` → `Built`, second → `Cache`, same `count()`; time the second in release (well under 500 ms).
- [ ] **Step 2: Run** `cargo test -p fefw-data --test cache` → FAIL.
- [ ] **Step 3: Implement** `cache.rs`, `names.rs`, re-exports.
- [ ] **Step 4: Run** `cargo test -p fefw-data` (all tasks) and `cargo test` (workspace) → PASS; `cargo clippy --workspace -- -D warnings` clean. Check `git status`: no file under `fixtures/`, no `names-*.bin`, no dump text staged.
- [ ] **Step 5: Update** `notes/status.md` (plan 2 done, plan 3 next; the support point-order outcome) and commit with message `Add name-table cache and Names lookups`.
