# Status

2026-12-22

## Decided
- Rust + gpui (gpui 0.3.0, gpui-component 1.0.0), user's choice over iced.
- Version 1 = core pages: Units, Convoy, Player, Supports, Flags.
- Name tables built from the user's dump plus mods, not copied from the reference.

## Plan position
1. Study reference and saves: done.
2. Design doc: approved 2026-12-20.
3. Plans: plan 1 (save engine) approved. Plans 2 (name tables) and 3 (gpui app) follow.
4. Building plan 1 on branch `plan-1-save-engine`: tasks 1-5 done (container, checker, object tree, player, units).
   Tasks 6-8 (convoy, flags, supports) and the tree stack fix done 2026-12-22. Task 9 (session: undo,
   verification, backups, safe writes) done 2026-12-22. Next: whole-branch review, then plan 2.
   Detailed ledger: `.superpowers/sdd/2026-12-20-plan-1-save-engine/progress.md` (git-ignored).

## Pending
- Whole-branch review of plan 1, then write plan 2 (name tables).
- Reference clone now at the session scratchpad; the oracle's default path in tools/oracle/run.ps1 is stale (pass -Reference; the reference sources sit at the repo root, not in src).
