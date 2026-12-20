# fefw-save-editor

Save editor for Fire Emblem: Fortune's Weave (PC recomp `fefw-recomp`), in Rust with gpui + gpui-component.

## Where things are

- Design: `docs/superpowers/specs/2026-12-20-fefw-save-editor-design.md`
- Status, plan position, pending items: `notes/status.md`
- Planned layout: `crates/fefw-save` (save engine, no UI), `crates/fefw-data` (name tables from the dump),
  `crates/fefw-app` (gpui app).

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
- Pin gpui and gpui-component to exact versions; upgrade on purpose.
- Behaviour the reference marks as inferred stays marked as inferred in the UI.
