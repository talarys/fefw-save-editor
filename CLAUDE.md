# fefw-save-editor

Save editor for Fire Emblem: Fortune's Weave (PC recomp `fefw-recomp`), in Rust with gpui-kit (gpui + gpui-component).

## Where things are

- Design: `docs/superpowers/specs/2026-12-20-fefw-save-editor-design.md`
- Status, plan position, pending items: `notes/status.md`
- Layout: `crates/fefw-save` (save engine, no UI), `crates/fefw-data` (name tables from the dump),
  `crates/fefw-app` (gpui app; `src/model` = testable page models, `src/ui` = gpui views).
- Manual UI test list: `notes/ui-checklist.md`. Plans: `docs/superpowers/plans/`.

## Building and running

- Toolchain pinned to Rust 1.100.1 in `rust-toolchain.toml` (gpui 0.3.0 needs it). `cargo fmt` is not installed for it.
- Checks: `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`.
- Run against a copy, never the real saves: `tools/smoke-copy.ps1` recreates `fixtures/run/` from `fixtures/slots/`,
  then `cargo run -p fefw-app -- --dir fixtures/run` (`--ini <fefw.ini>` picks the name sources; a missing file gives
  ids-only mode).
- `FEFW_START_PAGE=<Units|Convoy|Player|Supports|Flags>` opens that page first (smoke runs).

## Outside this repo (read-only)

- User's recomp: `S:\Recomps\Fire Emblem Fortune's Weave` (saves in `save\account\<id>\000\`, base romfs in
  `nup_dump\updates\131072\romfs`, mods in `mods\`, paths also in `fefw.ini`). Never write there except through the
  finished editor at the user's request.
- Reference editor (Python, no licence): https://github.com/Antiadvocate/fefw-editor. Study it for the format and
  rules; don't copy its code or its JSON tables.

## Rules

- Saves, the game dump, generated name tables and screenshots of them never go into Git. Test saves are copied into
  `fixtures/` (git-ignored).
- The save engine is tested against real slots: round-trip unchanged, and every edit type re-read after writing.
- Pin gpui-kit (the single UI dependency; it brings gpui and gpui-component) to an exact version; upgrade on purpose.
- Behaviour the reference marks as inferred stays marked as inferred in the UI.
- The repo is public: no dump data, generated name tables, or mod names/text in tracked files, tests or commit messages.
- **UI work: just code.** Workers write the code and make sure the app doesn't crash (it builds, tests and clippy pass, and a short smoke run starts without errors). They don't test the UI by clicking or screenshots. The user tests the UI by hand with `notes/ui-checklist.md`. Reports say which parts were never run in the app.
- Page logic goes in `crates/fefw-app/src/model` with tests in `crates/fefw-app/tests`; the end-to-end test is `tests/e2e.rs`.
- **Light process for UI-only changes.** Changes to layout, wording and views get no written design or plan and no reviewer pass: agree the behavior in chat, then one worker builds a whole page, with tests on the model rules only and a short smoke run. Anything that can change what is written to a save (engine, edit rules, save flow, convoy and stat rules) keeps the full process: design, plan, tests, and a review before merge.
