# Handoff

## State

0.0.22 scope is built.

- Capability-based fs access (issue #10), design in `docs/design/capabilities.md`:
  `fs::Root` (cap-std), typst reads only what `Allowed` admits, the asset pipeline reads
  through `Confine`, no `std::fs` outside `src/fs*`. No I/O failure reads as an
  answer: probes return `Result<bool>`, work after correct output warns, a garbled
  env var is `env::unicode` (`crate::env::Var`).
- Page identity phase 1, design in `docs/design/page-identity.md`: `Uid`
  (`src/content/uid.rs`), the `id` frontmatter field in every dialect, `page.id` and the
  listing row's `id`, duplicate and malformed errors, `PageId` renamed `PageKey`,
  `baudelaire new` stamps, `baudelaire id` stamps the rest (`src/content/stamp/`).

## Next

1. Release prep for 0.0.22.
2. Page identity phase 2 (announce record key) and phase 3 (ledger and redirects) are
   designed, not scheduled.

## Open

None. Each milestone ends with `just ci` green and a commit.
