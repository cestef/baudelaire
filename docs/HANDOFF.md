# Handoff

## State

Issue #10, capability-based fs access. Design and decisions:
`docs/design/capabilities.md`. Milestone 1 (own fs through `Root`) in progress.

## Next

1. M1: split `src/fs.rs` into `fs/`, add `cap-std`, `fs::Root`, `Op::Escape`,
   `Walk` over `Dir`; port statics, prune, clean, serve routes, deploy reads,
   theme install/update/remove.
2. M2: typst reads through roots and the allow-list; `paths { include }`
   replaces `serve { include }`; seal directory themes; markers via
   `Files::resolve`.
3. M3: asset pipeline (`Confine`, grass, rolldown load, pinned tsconfig, bytes
   for image and encre-css).
4. M4: port the rest of `std::fs`, `disallowed_methods` lint with a negative
   control.

## Open

None. Each milestone ends with `just ci` green and a commit.
