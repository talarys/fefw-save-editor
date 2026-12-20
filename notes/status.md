# Status

2026-12-20

## Decided
- Rust + gpui (gpui 0.3.0, gpui-component 1.0.0), user's choice over iced.
- Version 1 = core pages: Units, Convoy, Player, Supports, Flags.
- Name tables built from the user's dump plus mods, not copied from the reference.

## Plan position
1. Study reference and saves: done.
2. Design doc: approved 2026-12-20.
3. Plans: plan 1 (save engine) approved. Plans 2 (name tables) and 3 (gpui app) follow.
4. Building plan 1 on branch `plan-1-save-engine`: tasks 1-5 done (container, checker, object tree, player, units).
   PAUSED 2026-12-20 for the user's quota. Resume with tasks 6-8 (convoy, flags, supports) plus a fix so the tree
   reader doesn't need a big stack, then task 9 (session), then a whole-branch review.
   Detailed ledger: `.superpowers/sdd/2026-12-20-plan-1-save-engine/progress.md` (git-ignored).

## Pending
- Resume plan 1 at task 6 when the user says so.
- The app (plan 3) must parse slots on a thread with a large stack unless the tree reader is fixed first.
