# Handoff

## State

Issue #10, capability-based fs access. Design and decisions:
`docs/design/capabilities.md`. Milestone 1 (own fs through `Root`) is done:
`fs::Root` (cap-std), `Op::Escape`, `fs::Beneath`; theme install/update/remove,
statics, layers, prune, publish swap, serve routes and deploy read through
roots. `Walk` (path-based, following) remains for content discovery and fonts.

## Next

1. M2: typst reads through roots and the allow-list; `paths { include }`
   replaces `serve { include }`; seal directory themes; markers via
   `Files::resolve`.
2. M3: asset pipeline (`Confine`, grass, rolldown load, pinned tsconfig, bytes
   for image and encre-css). `Layered` already carries its layer's `Root`.
3. M4: port the rest of `std::fs` (page and emitter writes into `dist`,
   `graph/`, memo, scratch), `disallowed_methods` lint with a negative control,
   and fix every swallowed error the M1 inventory listed.
4. Page identity phase 1 (`docs/design/page-identity.md`): `Uid`, `id` field,
   `page.id` exposed, duplicate/malformed errors, `PageKey`, `new` stamps,
   `baudelaire id`. Phases 2 (announce rkey, publication off `self`) and 3
   (ledger) are designed, not scheduled.

Release target 0.0.22: all of the above plus what is already on `main`.

## Open

None. Each milestone ends with `just ci` green and a commit.
