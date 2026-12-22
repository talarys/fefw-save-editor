# Oracle

`run.ps1` runs the reference editor (downloaded code, no licence, never copied into this repo) over
`fixtures/slots` and writes one JSON per slot to `fixtures/oracle/` (git-ignored). It uses its own venv
(`tools/oracle/.venv`, `zstandard` only), `python -I`, and removes `GH_TOKEN`/`GITHUB_TOKEN` first.
`dump.py` is read-only. Keys are listed in the plan (Task 2). Notes: `hp` and `max_hp` both come from
the u16 at unit+64 (the reference's `max_hp`); `u16_at_66` is the value at +66. A slot with no
convoy has `convoy: null`.
