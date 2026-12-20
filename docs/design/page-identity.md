# Page identity: separating what a page *is* from where it *sits*

Status: accepted. Phase 1 is built; phases 2 and 3 are designed, not scheduled.

## The problem

Three questions, two overlapping answers:

| Question | Today's answer | Stable under rename? |
|---|---|---|
| Which page is this? (identity) | `PageId` = `collection/slug` | No |
| What is it right now? (content) | `graph::Hash` (blake3) | No, by design |
| Where does it sit? (position) | source path, permalink, `PageId` | No, by design |

`content/page.rs` calls `PageId` a "stable identifier for a page within the site". It is
stable across *languages* (translation matching pairs `about.typ` with `about.de.typ`
because both key to `pages/about`), not across time. Rename the file or set a `slug` and
the page becomes a different page.

Position doing identity's job costs two things:

1. **Announce.** `Rkey::derived(&doc.path)` hashes the permalink. A rename makes the
   reconcile pass PUT a new record and DELETE the old one, so the `at://` URI changes
   and every reference to it dangles.
2. **Redirects.** A rename is invisible to the build. The author has to notice and
   hand-write `redirect: ("/old/",)`, or the old URL 404s.

## The inversion that makes this cheap

jj keeps change ids in an operation log because a commit is immutable: you cannot write
an id into an object you are about to replace. A `.typ` file is edited in place and
moved with `git mv`, so its id can live **inside it**, and every move carries it for
free: no log, no rename detection, no VCS coupling, and it survives a tarball or a
depth-1 clone.

Only *history* ("which URLs did this page have") needs a log, because it is not
recoverable from the current tree. That alone justifies the ledger in phase 3.

## Design

### Three types, three questions

- **`Uid`** (new): identity. Random, assigned once, never derived from content or
  location. Frontmatter key `id`.
- **`graph::Hash`** (exists): content. Unchanged.
- **`PageKey`** (renamed from `PageId`): position, `collection/slug`. Its doc says it is
  positional and not stable across renames. The rename touches about eight files; the
  old name is what let position stand in for identity.

### Where the uid lives

One row in `FIELDS` (`content/frontmatter/mod.rs`), so every dialect reads it:

```typ
#let frontmatter = (
  id: "3lbm7wqk2fh6x",
  title: "Hello",
)
```

```yaml
---
id: 3lbm7wqk2fh6x
title: Hello
---
```

It survives `git mv`, a file-manager rename and a fresh clone, needs no VCS, and a
changed id shows up in review as a changed line.

Generated pages (taxonomy terms, listings, profile pages) have no source file and never
get a uid; they keep positional identity.

### Format

The uid is shaped like an atproto TID: **13 characters of the base32-sortable alphabet,
63 random bits** (top bit clear).

- It is the announce record key verbatim. `site.standard.document` declares
  `key: "tid"` (its `com.atproto.lexicon.schema` record on standard.site's PDS), so the
  key must match `^[234567abcdefghij][234567abcdefghijklmnopqrstuvwxyz]{12}$`.
  `Rkey::derived` already produces this shape, so one alphabet (`atproto::id`'s
  `ALPHABET`) serves both.
- Filename-safe, URL-safe, no ambiguous characters.
- 63 bits: a collision is a birthday problem at about 3 billion pages per site, and a
  duplicate is a hard error anyway (below).
- Parsed strictly: exactly 13 characters from the alphabet, top bit clear. One value has
  one spelling, so duplicate detection compares values and strings alike.

`getrandom` is already in the tree (via the crypto stack), so it adds no code; it is named as a direct dependency because cargo needs that to call it.

Rejected:
- **26-character Crockford base32 of 128 bits.** Not a valid TID, so it cannot be the
  document's record key, and the extra bits buy nothing at site scale.
- **ULID.** Its timestamp duplicates `date` and publishes the authoring time in a public
  record key.

### Who assigns it (the hard invariant)

**No build writes to a source file.** Not `build`, not `serve`, not `check`:

- the cache assumes a build is deterministic;
- under `serve`, writing into the watched tree retriggers the build forever;
- CI trees go dirty and reviews get noisy.

So a uid is assigned in exactly two places, both explicit:

- `baudelaire new` stamps one into the page it scaffolds.
- `baudelaire id` stamps every page that has none, prints what it stamped, and touches
  nothing else. It is how an existing site migrates.

A page without a uid behaves exactly as today, so the feature is opt-in per page.

### How a page is stamped

Stamping edits frontmatter structurally, never by string search:

| Source | Edit |
|---|---|
| `.typ` | parse with `typst-syntax`; when `frontmatter` is bound to a dict literal, insert `id: "…",` as its first entry, keeping the file's indentation |
| `.md`, YAML / TOML / KDL fence | insert the key as the fence's first line, in the fence's own syntax (the dialect modules in `content/markdown/frontmatter/` already know which one) |

When the frontmatter is not a literal (`#let frontmatter = base + (title: "x")`, a
function call), `id` refuses that page with a typed diagnostic that prints the line to
add by hand, and moves on. It never guesses.

Pages that already carry an `id` are skipped. A non-uid `id` (a site already using the
key for its own data) is the malformed-uid error, whose help says to rename the site's
key.

### In templates

`page.id` is the uid, or `none` for an unstamped page. Authors get a stable anchor and a
stable DOM id.

The id sits in the page's source, so stamping changes the source bytes and every
stamped page rebuilds once. That is the right cost for a one-time migration, and it
means the uid needs no separate place in the fingerprint.

### New failure modes

Each is a typed diagnostic in `error/content.rs`, one class per error:

- **Duplicate uid.** Copying a file copies its id. Two pages with one uid is a hard error
  at discovery, labelling both sources. The common case is starting a translation by
  copying `about.typ` to `about.de.typ`, so the help says so: delete the `id` line from
  the copy and run `baudelaire id`.
- **Malformed uid.** Wrong length, alphabet or type. Hard error, never a silent fallback
  to positional identity.

## Phases

Each ships alone and changes nothing for an unstamped site.

1. **Identity.** `Uid`, the `id` field, `page.id`, duplicate and malformed detection,
   `PageId` renamed `PageKey`, `new` stamps, `baudelaire id`. Nothing consumes the uid
   yet.
2. **Announce record key.** See below.
3. **Ledger and automatic redirects.** See below.

### 2. Announce

`document_uri(did, path)` becomes `document_uri(did, uid)` for a stamped page, with the
uid as the rkey. An unstamped page keeps `Rkey::derived(path)`.

- A stamped page that moves keeps its `at://` URI; the record's content updates with
  the new URL.
- `SkipCache` (`announce/mod.rs`) keys by uid. The first run after upgrade re-sends
  everything, which its doc already calls harmless: sends are idempotent and deletions
  diff against the remote.

The publication record has the same problem today: it is written under the rkey
`self` (`PUBLICATION_RKEY`), and `site.standard.publication` also declares
`key: "tid"`. It works only because a PDS does not validate a lexicon it does not know.
Phase 2 moves it to a TID too, through the same confirm-and-move path, since every
document's `site` field names the publication's `at://` URI and must move with it.

**Cost:** moving existing records from the path-derived key to the uid is a create plus
a delete, since atproto has no rename. It runs PUT-new then DELETE-old, so a failure
leaves a duplicate, not a gap, and it sits behind an explicit confirmation listing every
record that moves. After that, renames are free.

### 3. Ledger and redirects

`baudelaire.lock`-shaped, at the project root, committed, opt-in through a
`history { }` block:

```kdl
// uid -> permalinks it has occupied, newest first
page "3lbm7wqk2fh6x" {
  permalink "/posts/hello-world/"
  permalink "/posts/hello/"
}
```

The build **reads** the ledger and never writes it, which keeps the invariant above:

- For a stamped page, every ledger permalink that differs from the current one gets a
  redirect stub pointing straight at the current one, so there are no chains.
- A current permalink the ledger lacks is drift. `build` warns, `check` fails, and both
  name `baudelaire id`, which records the current permalinks alongside stamping. CI
  catches an uncommitted ledger the way `--locked` catches a stale `Cargo.lock`.
- Stubs go through the same `Claim` path as manual `redirect` frontmatter
  (`content/mod.rs`): prune leaves them alone, a stub colliding with a real page fails
  the existing uniqueness check, and language scoping reuses `engine/emit/redirect.rs`
  rather than copying it.
- Manual `redirect` keeps working for URLs that were never this page's permalink (an
  import from an older site).

Rejected: reading old permalinks out of git or jj history. Slow, ties the build to two
VCS CLIs, and silently returns nothing under `actions/checkout`'s default depth-1 clone,
which is exactly where a wrong answer ships.

## Parked, with reasons

- **Cache keyed by uid.** The earlier draft promised that a moved page would reuse its
  compile. It cannot: a page's fingerprint includes its permalink and the wrapper's
  `#include` of its source path (`Prepare::input`, `Prepare::identity`), and typst's
  own memoization keys on the `FileId`. A moved page misses whatever the manifest is
  keyed by. Re-keying the manifest would be churn with no reuse to show for it.
- **Translations stay on `PageKey`.** The uid answers "same page across time", not
  "same page across languages". Moving `about.typ` and `about.de.typ` together keeps
  them paired positionally, and a `translation` field naming another uid would be a
  second home for what the file layout already says.

## Touch list (phase 1)

| File | Change |
|---|---|
| `src/content/uid.rs` | new: `Uid` (`FromStr`, `Display`, random generation, serde) |
| `src/atproto/id.rs` | `ALPHABET` and `Rkey::tid` shared with `Uid`; the module is built in every flavor, only the client stays behind `announce` |
| `src/content/page.rs` | `PageId` renamed `PageKey`; `Page::uid()` reads `Frontmatter::id`, the one home of the value |
| `src/content/frontmatter/mod.rs` | one `FIELDS` row |
| `src/content/discovery.rs` | duplicate detection |
| `src/error/content.rs` | duplicate uid, malformed uid, unstampable frontmatter |
| `src/engine/compile/prepare.rs` | `page.id` in the template binding |
| `src/cli/scaffold/draft.rs` | `new` stamps |
| `src/cli/id.rs`, `src/content/stamp/` | new: the backfill subcommand; the structural edits live in `stamp/` (`literal.rs` for typst, `fence.rs` for markdown), each edit read back before it is written. Ids are written quoted in every dialect, so a YAML scalar like `2e5...` is never read as a number |
| `docs/content/write/` | the `id` field, `baudelaire id`, `page.id` |
