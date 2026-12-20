# Handoff

## State

Issue #10, capability-based fs access. Design and decisions:
`docs/design/capabilities.md`. Milestones 1, 2 and 3 are done.

- M1: `fs::Root` (cap-std), `Op::Escape`, `fs::Beneath`; theme install/update/remove,
  statics, layers, prune, publish swap, serve routes and deploy read through roots.
  `Walk` (path-based, following) remains for content discovery and fonts.
- M2: typst reads only what `Allowed` admits (`paths { include }` replaces
  `serve { include }`); markers resolve through `Project::locate`; directory and
  package themes are mounts served through the theme's `Root`; `layout` keys are
  `Contained`.
- M3: `asset::Confine` reads the theme's assets through the theme's `Root` and the
  project through `Allowed::permit`; grass and rolldown (`load` returns the source)
  read only through it; no tsconfig unless pinned; `Layered` has no path, handlers
  read through `Layered.root`; raster size from bytes (`ImageFormat::dimensions`);
  encre-css config parsed from text (`toml` added).

## Next

1. M4: port the rest of `std::fs` (page and emitter writes into `dist`, `graph/`,
   memo, scratch), `disallowed_methods` lint with a negative control, and fix
   every swallowed error the M1 inventory listed. Includes the marker reads
   (`ImageRef`, svg, `compile/image.rs`, `digest_of`) that still open a located
   path; see M3's residuals in the design doc.
2. Page identity phase 1 (`docs/design/page-identity.md`): `Uid`, `id` field,
   `page.id` exposed, duplicate/malformed errors, `PageKey`, `new` stamps,
   `baudelaire id`. Phases 2 and 3 are designed, not scheduled.

Release target 0.0.22: all of the above plus what is already on `main`.

## Open

None. Each milestone ends with `just ci` green and a commit.
