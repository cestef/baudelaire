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
   `graph/`, memo, scratch), `disallowed_methods` lint with a negative control.

## Open

None. Each milestone ends with `just ci` green and a commit.
