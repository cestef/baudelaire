# Capability-based filesystem access

Status: accepted and fully built (issue #10). Milestones 1 to 4 are done.

## Threat model

A theme is untrusted: its `theme.kdl`, templates, scripts, stylesheets and the
symlinks it ships. The site's own `config.kdl`, content and hooks are trusted.
A theme must not make a build read outside the files it is allowed to read,
publish a file the site did not mean to publish, or write anywhere but the
output and its own install directory.

Out of scope: subprocesses (`hooks`, `git`, the editor, snippet checkers) run
with ambient authority and are configured by the site alone; mount points
inside a root are crossed, as Go's `os.Root` and cap-std both do.

## What is there today

Three hand-rolled containment idioms, each written out at its call site:

| Idiom | Where | Weakness |
|---|---|---|
| lexical `Contained` | 14 callers, `Reach` for theme.kdl paths | follows symlinks |
| canonicalize + `starts_with` | `Theme::part`, `Sealed`, `Confine`, `Walk::inside`, `Prune::owns`, `Route::within`, `Open::resolve`, `clean::removable` | check then reopen by path (TOCTOU) |
| `under_real` | theme install/uninstall, `verbatim` | same, plus a dangling link in an ancestor reads as absent |

About 35 direct `std::fs` calls bypass `crate::fs`, and `graph/` aliases
`std::fs` as `fs`.

Holes found by the inventory that no idiom covers (all reachable from a theme):

1. **A theme template reads the whole project.** Typst's project `FsRoot` serves
   any file under the root, so `read("/.env")` or `#import "/.git/config"` from a
   theme template works, and the result can be published.
2. **Asset markers publish any project file.** A template can hand-write a
   `baudelaire:asset:` `<img>` or the SVG marker; `externalize.rs` and `svg.rs`
   resolve it with `root.join(vpath)` and copy or inline it.
3. **`Confine` admits the whole project** for rolldown and grass imports, and
   grass's `read` is unconfined (only `is_file` checks).
4. **rolldown reads around the hook**: oxc_resolver walks up for `tsconfig.json`
   and `package.json`, and follows `extends`, above the project root.
5. **Directory themes are not sealed**; only package themes go through `Sealed`.
6. **`template` keys are plain text**, so a theme's collection can name
   `../x` (an existence probe today; typst refuses the import).

And one functional bug on the way: `svg.rs`, `externalize.rs` and
`compile/image.rs` resolve with `root.join` instead of `Files::resolve`, so a
mounted package theme's `image("x.png")` points at a path that does not exist.

## Prior art

| | Symlink inside root | Symlink out | `..` | Absolute | Platforms |
|---|---|---|---|---|---|
| cap-std 4 `Dir` | followed | refused | allowed while beneath | refused | Linux openat2, else per-component |
| Go 1.24 `os.Root` | followed | refused | allowed while beneath | refused | all, lexical on js/plan9 |
| libpathrs | followed (or `NO_SYMLINKS`) | refused | bound to root | refused | Linux only, MPL/LGPL |
| `rustix::openat2` | per flags | per flags | per flags | per flags | Linux only, no fallback |

cap-std is the pick: cross-platform, pure Rust, Bytecode Alliance, wasmtime's
WASI layer. One `openat2` per open on Linux 5.6+. Its escape error is a bare
`PermissionDenied` ("a path led outside of the filesystem"), so we map it once
into a typed error.

## Design

### One type per root

`fs::Root` wraps a `cap_std::fs::Dir` with the path it was opened from (for
diagnostics only, never to reopen). Every root is opened once, with the
ambient-authority token, in one module, so `grep ambient_authority` lists every
ambient open:

| Root | Opened at | Who reads | Who writes |
|---|---|---|---|
| project | `cli::Root::enter` | content, data, the site's templates (unsealed, allow-listed: decision 4) | `config set`, scaffold, mirror |
| theme | `Theme::resolve` | the theme's templates, assets, static, theme.kdl | none |
| installed theme | `theme add/update/remove` | the lock | its own install |
| dist | build start | `serve`, deploy | build, prune |
| scratch, cache | build start | build | build |
| package | after `obtain` | typst | typst-kit (download) |

Our own reads, writes, walks, copies, renames and removals take a `&Root` and a
relative path. `Contained` stays as the lexical parse of a relative path, which
cap-std then resolves without escaping. `under_real`, `Theme::part`, `Sealed`,
`Walk::inside`, `Prune::owns` and `Route::within` are deleted. `clean::removable`
stays: it guards a site misconfiguration (a `dist` that is the root or an
ancestor of it), not a theme escape.

A symlink whose target is an absolute path is an escape to cap-std even when it
points back inside the root; a relative link inside the root is followed. So is a
`verbatim` entry that is a link inside its page's directory, which `under_real`
used to refuse.

`serve` opens the dist root per request rather than once: a build replaces the
directory between requests, and a handle opened before would serve the old one.

A directory is removed as an entry of its parent, never through its own handle,
so removing a directory that is a link fails instead of emptying the target
(`Lock::prune`).

### Escape is a typed error

`FsError` gains `Op::Escape`, produced from the one place that maps cap-std's
escape (decision 5). A guard refusal stays a domain error where the
domain has words for it (`ThemeError::linked`).

### Walk over a `Dir`

`fs::Beneath` (from `Root::beneath`) recurses over a `Root` and cannot leave it,
so the canonical-prefix check goes. It yields relative paths, so the caller
reads through the same handle the walk used (closes the `Static::place` copy
race); a link out of the root is omitted, as before. A link to a sibling is
walked under both names; only a link to a directory already on the way down
ends its branch. The path-based `fs::Walk` follows every link and checks
nothing, so it stays for the unsealed project only (content discovery, font
digests), where following a link out is on purpose; a theme path never goes
through it. `cap-std-ext::walk` exists, but
our walk needs sorting and the `.git`/lock skips, so it stays ours.

### Typst reads through our loader

`Files` implements typst-kit's `FileLoader` already. `SystemFiles::load` and
`FsRoot::load` are replaced by reads through the project, theme and package
`Root`s. Directory and package themes are then sealed the same way, and
`svg.rs`, `externalize.rs` and `compile/image.rs` resolve through
`Files::resolve`, fixing the mount bug.

### Asset pipeline

- grass: our `grass::Fs` impl reads through the `Root`s, `read` included.
- rolldown: the `load` hook returns the module's source read through a `Root`,
  so rolldown never opens a module itself. The tsconfig is always pinned, so
  oxc_resolver has no reason to walk up.
- `image::image_dimensions(path)` and `encre_css::Config::from_file(path)` take
  bytes read through a `Root`.

### What stays ambient

fontdb's scans (`typst { fonts }` and `TYPST_FONT_PATHS`, site-owned), typst-kit's
package download and unpack, `notify` watches, oxc_resolver's `node_modules`
lookups, russh's key load (site-owned), and every subprocess. Each is listed in
`fs::ambient` next to the token, with why.

## Decisions

1. **Typst reads are allow-listed.** Typst cannot tell a theme template's
   `read()` from the site's own, so the list applies to every compile: the
   `paths` directories (content, templates, assets, static), the theme, the
   generated `.baudelaire/site` modules, entity sources, and the globs in a new
   `paths { include }`. That list replaces `serve { include }`, which already
   names "anything else a build reads" for the watcher, so one list both gates
   reads and drives reloads, and forgetting an entry fails the build instead of
   silently not reloading. `paths` is a site-owned section, so a theme cannot
   widen it.
2. **Asset markers resolve through the same allow-list and the theme mount**
   (`Files::resolve`), so a hand-written marker reaches nothing a `read()`
   could not. No nonce.
3. **Symlinks inside a root are followed** while they stay beneath it, refused
   when they leave (cap-std's default, same as Go's `os.Root`).
4. **The project root stays unsealed**, as before: a link out of it is one the
   site's author committed, and content discovery follows such links on
   purpose. The allow-list is checked on the virtual path. Theme files are read
   through the sealed theme root whether the theme is a package or a directory.
5. **Escape detection is typed, not textual.** cap-std builds its escape error
   with `io::Error::new`, so it carries no OS errno, while a real `EACCES` always
   does: `PermissionDenied` with `raw_os_error() == None` is an escape. Checked
   in one function, with a test that pins it against cap-std's behaviour.

## Milestones

1. **Own fs through `Root`** (done). `src/fs.rs` splits into `fs/` (`root`,
   `beneath`, `walk`, `contained`, `ops`, `resolve`); `fs::Root` and the escape
   error; `Beneath` over a `Root`;
   statics, prune, clean, serve routes, deploy reads, theme install/update/remove
   through their roots; `under_real`, `Walk::inside`, `Prune::owns`,
   `Route::within` deleted.
2. **Typst reads** (done). `Files` loads through the roots and `Allowed`
   (`world/allowed.rs`; `Reads` and `Reach` were taken), checked on the project
   arm of the loader and in `Project::locate`, the one resolver the `svg` and
   image markers use (fixes the package-theme image bug). `paths { include }`
   replaces `serve { include }`, which is refused through `Section::MOVED` with
   the new spelling named. A directory theme is a mount like a package, both
   served through the theme's `Root`; package files are read through a root
   opened at the package; `Sealed` and `Theme::part` are gone (`Part` opens a
   theme directory through the root). Template keys are checked as `Contained`
   by a `layout` shape, on six keys (collection, paginate, taxonomy listing,
   cards, pdf, bundle) rather than the two the plan named.

   Deviations: a link inside `content`, `templates`, `assets` or `static` that
   leads elsewhere in the project is the author's own and is admitted, found by a
   rescan when a path misses the list, so a link added mid-session is seen. A
   theme part (`static/`, `assets/`, `theme.kdl`) that links out of the theme is
   still read as absent rather than refused, as the existing test and docs say.
   Entity `pages` and `data` sources are admitted by their config keys.
3. **Asset pipeline** (done). `Confine` (`engine/asset/confine.rs`) places a path a
   compiler asks for: under the theme's assets it reads through the theme's `Root`;
   under the project it asks `Allowed::permit` (the one home of "what a build may
   read", split out of `admit(FileId)`) and reads through the project `Root`;
   anything else is refused. The old canonical-prefix check is gone, not kept: the
   rewrite replaced it in the first commit. Paths are compared lexically after
   making them absolute, against both the root's own spelling and its canonical one,
   since the resolver hands back real paths; the read itself is always through the
   `Root`, so a lexical match cannot widen what is read. grass's `Fs` (`Reads`)
   confines `is_dir`, `is_file`, `read` and `canonicalize`; rolldown's `load` hook
   returns the source, so rolldown opens no module. With no `assets { tsconfig }`
   the bundler gets `TsConfig::Auto(false)`: no discovery, so no walk above the
   project. `Layers` opens each root once; handlers take `&Layered` and read through
   `Layered.root`, and the `path` field is gone. A raster's size is read from bytes
   (`ImageFormat::dimensions`); encre-css's config is read through the project root
   and parsed with `toml` (encre-css only has `from_file`).

   Deviations and residuals:
   - Behaviour change: a site with a `tsconfig.json` it never pinned no longer has it
     applied. Pin it with `assets { tsconfig }`.
   - A file elsewhere in the project that a stylesheet or script imports now needs
     `paths { include }`, as a typst `read()` does.
   - A project file refused to grass that exists is reported as outside the
     allow-list; a path outside the project and the theme is just not found (an
     existence probe would be ambient). The bundler differs: oxc_resolver stats a
     specifier before the `load` hook runs, so an existing file outside the list
     is reported as refused, with its path, and a missing one fails resolution.
     That tells a theme whether a path exists, never what it holds.
   - `node_modules` is not admitted on its own: a script importing a package
     needs `paths { include "node_modules/**" }`. Explicit over convenient, since
     the list is the one place that says what a build reads.
   - A pinned tsconfig's `extends` is followed by oxc_resolver, ambient, as are its
     `node_modules` and `package.json` lookups. Not refused: rolldown does not expose
     the resolver's file system and `extends` is parsed inside it.

   Review fixes after M2 and M3 (each with a negative-control theme fixture):
   - **A theme names only paths the site reads.** Every path a `theme.kdl` sets
     (entity sources, `tailwind { scan, config }`, `tsconfig`: `Config::reached`)
     that the site did not also set (`Config::themed`, known from the two passes
     of `Config::load`) must be under what the site-owned keys admit, or the
     build fails with `theme::unread`. Before, `content { entities { x { data
     ".env" } } }` in a theme made `/.env` readable by every template, and
     `tailwind { config ".env" }` quoted it in a parse error. Admitting a checked
     path adds nothing, so `Allowed` cannot be widened by a theme.
   - **A theme's own links admit nothing.** The on-miss rescan for author links
     skips the theme's directory, so a directory theme under `assets/` cannot
     ship `leak -> ../../../.env` and have `/.env` admitted.
   - **A mounted theme file resolves to its real path.** `Files::resolve`
     canonicalizes through the theme's `Root`, refusing an escape, so a marker
     reader opening the path cannot follow a link out of the theme. The later
     by-path reads of that symlink-free path leave only a concurrent swap, which
     needs a process racing the build; a theme is files.

   Review fixes after M3:
   - `Confine::canonicalize` returns the real path, so a linked stylesheet
     resolves its imports beside its target and two spellings are one module.
   - `Allowed::admits` tells a refusal from a failure to look for links; `Confine`
     propagates the failure where its caller can return one (grass's `is_file`
     and `is_dir` answer yes or no, so there it is `false`).
   - Link discovery (`Walk::links`) never enters a link, so a link to `/` in a
     source tree costs one entry. A link inside a linked directory is not
     followed further; the directory's own target is admitted.
   - An image's size is read from its header through a buffered reader, not the
     whole file.
   - The bundler clears a stale refusal before each run, and takes only the entry
     chunk's own `sourcemap_filename` as its map.
   - An unpinned `tsconfig.json` where the search used to find it warns.
4. **No new ambient fs** (done). Every `std::fs` call and `Path` probe in the library
   goes through `crate::fs` (path facade) or a `Root`. `clippy.toml` lists the
   `std::fs` free functions, `Path::{exists, is_file, is_dir, metadata,
   symlink_metadata, canonicalize, read_dir, read_link, try_exists}` and the types
   `File`, `OpenOptions`, `DirBuilder`; `src/lib.rs` denies both lints for the
   library crate, and `Cargo.toml` allows them for the tests and benches, which are
   other crates and build fixtures freely. `src/fs/ops.rs` and `src/fs/resolve.rs`
   carry the only `#[expect(clippy::disallowed_methods, clippy::disallowed_types)]`.
   Those expectations are the negative control: a facade that stops calling
   `std::fs`, or a lint that stops firing, fails the build as an unfulfilled
   expectation.

   No I/O failure is read as an answer. The rule per site: an expected outcome is
   matched by kind (`FsError::absent` is `NotFound` or `NotADirectory`, which
   `fs::present` turns into `None`; `Root::remove_empty_dir` also accepts
   `DirectoryNotEmpty`), anything else propagates. The probes follow it:
   `fs::exists`, `is_file`, `is_dir`, `is_symlink` and the `Root` ones return
   `Result<bool>`, and `fs::canonical` and `fs::resolved` fall back to the lexical
   spelling only for a path that is absent. A link out of a `Root` is an escape
   error from a probe too, so `verbatim` reports it as outside the page's folder.

   Where the caller's question is yes-or-no and a wrong yes only costs work, a
   failure is the safe answer and the work that follows reports it: a cache entry
   whose dependency cannot be hashed is a miss, a sidecar or bundle that cannot be
   looked at is drawn again, a changed path the watcher cannot resolve warns
   (`ChangeUnresolved`) and rebuilds. A compiler that asks yes-or-no through a
   foreign trait (grass's `Fs`, rolldown's load hook) is answered no or handed a
   `Withheld`, and `Refused` keeps the typed reason for the compile error.

   Work after correct output warns where it fails: the build cache's pruning
   (`CacheUnpruned`), a cached page that cannot be read (`CacheUnread`, compiled
   again), the asset memo (`MemoUnsaved`), mtime stamps (`Unstamped`), emptied
   directories in `dist` (`PruneKept`), the tree an asset publish moved aside
   (`AsideKept`), an SSH teardown (`SessionUnclosed`), a dev-server response the
   browser did not hang up on (`ResponseUnsent`), an editor's exit
   (`EditorUnreaped`). A rollback that fails while handling an earlier error is
   `Unrestored`: the first error is its source and the rollback failure is related
   (asset publish, build cleanup, an upload's staging file, `fs::write_atomic`).

   A source read again only to decorate a diagnostic (an entity's profile, a
   broken link's page, a lint finding's file, a duplicate id) that cannot be read
   keeps the diagnostic and relates an `Unread` note saying why. A dependency typst
   read that cannot be resolved to a path fails the compile; only a generated
   module, served from memory, has none. Environment variables go through
   `crate::env::Var`: one that is set but not UTF-8 is `env::unicode`, never unset,
   which a `${VAR:-default}` would otherwise turn into its default.

Each milestone adds a negative-control e2e per hole it closes: a theme fixture
that tries the escape and must fail.
