# Handoff

## State

Issue #10, capability-based fs access, is fully built. Design and decisions:
`docs/design/capabilities.md`. Milestones 1 to 4 are done.

- M1: `fs::Root` (cap-std), `Op::Escape`, `fs::Beneath`; theme install/update/remove,
  statics, layers, prune, publish swap, serve routes and deploy read through roots.
- M2: typst reads only what `Allowed` admits (`paths { include }`); themes are mounts
  served through their `Root`.
- M3: the asset pipeline reads through `Confine`; no tsconfig unless pinned.
- M4: no `std::fs` outside `src/fs*` (`clippy.toml`, denied in `src/lib.rs`, one
  `#[expect]` on the facade as the negative control). Swallowed I/O errors are
  matched by kind, warned (`CacheUnsaved`) or propagated; failed rollbacks are
  `Unrestored`. `fs::present` and `Root::remove_empty_dir` are the shared
  "expected outcome" helpers.

## Next

1. Page identity phase 1 (`docs/design/page-identity.md`): `Uid`, `id` field,
   `page.id` exposed, duplicate/malformed errors, `PageKey`, `new` stamps,
   `baudelaire id`. Phases 2 and 3 are designed, not scheduled.

Release target 0.0.22: all of the above plus what is already on `main`.

## Open

None. Each milestone ends with `just ci` green and a commit.
