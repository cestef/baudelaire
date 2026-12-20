#let frontmatter = (
  title: "Configuration",
  order: 1,
)
#import "/templates/theme.typ": callout

One `config.kdl` at the project root, in #link("https://kdl.dev")[KDL]. Every key
has a default, so you only write what you want to change.

```kdl
site "My Site"
url "https://example.com"
author "Ada"
lang "en"

paths {
  content "content"
  dist "public"
}

links {
  style "clean"
}

generate {
  sitemap #true
  feed {
    formats "rss" "atom"
    limit 20
  }
}
```

A one-line `config.kdl` holding `site "My Site"` is a valid site. `--config`
points at a file somewhere else, `--root` at a different project directory.

== KDL basics

```kdl
// a line comment
prune #true                 // booleans are #true and #false
serve { port 1821 }         // a block groups keys under a name
links { style clean }       // a simple word needs no quotes
hooks {
  before #"tailwindcss -i "assets/_app.css" -o "assets/style.css""#
}
```

Booleans are `#true` and `#false`. A bare word parses as a string, so
`style clean` and `style "clean"` are the same; quote anything with spaces,
slashes, or punctuation. A raw string `#"..."#` keeps inner quotes intact, which
is what a hook command usually needs, and `"""` opens a multi-line one.

== The shape of the tree

Each top-level block answers one question. The page that covers it in full is on
the right.

#table(
  columns: 3,
  align: (left, left, left),
  table.header([Block], [Answers], [See]),

  [`site`, `url`, `lang`, `author`, `description`],
  [The site's name, canonical base URL, default language, author, and what it is in one line.],
  [#link("reference.typ")[reference]],

  [`theme`],
  [The templates and assets this site layers over.],
  [#link("../theming/using.typ")[themes]],

  [`paths`],
  [Where the content, output, asset, template and static trees live.],
  [#link("../write/pages.typ")[pages]],

  [`content`],
  [What counts as a page, and how pages group.],
  [#link("../write/pages.typ")[pages], #link("../collections/defining.typ")[collections]],

  [`languages`],
  [The languages of a multi-language site.],
  [#link("../write/i18n.typ")[multiple languages]],

  [`assets`],
  [How CSS, JavaScript and images are processed.],
  [#link("../build/assets.typ")[asset pipeline], #link("../build/images.typ")[images]],

  [`html`],
  [What the emitted markup carries.],
  [#link("../write/pages.typ")[pages], #link("../build/generate/meta.typ")[meta tags]],

  [`links`],
  [Permalink shape, and how hard a broken link fails.],
  [#link("../write/pages.typ")[pages]],

  [`redirects`],
  [Old paths no page owns, where each one moved, and how a host is told.],
  [#link("../collections/redirects.typ")[redirects]],

  [`check`],
  [What the build verifies: links, markup, size budgets.],
  [#link("../build/linting.typ")[linting & budgets]],

  [`security`],
  [Integrity hashes and the content security policy.],
  [#link("../ship/security.typ")[integrity & CSP]],

  [`generate`],
  [What gets written beside the pages.],
  [#link("../build/generate/search.typ")[search], #link("../build/generate/feeds.typ")[feeds], #link("../ship/hosts/static-hosts.typ")[static hosts]],

  [`artifacts`],
  [What a page is drawn as beyond its HTML.],
  [#link("../build/generate/cards.typ")[cards], #link("../build/generate/pdf.typ")[PDFs]],

  [`navigation`],
  [How a visitor moves between built pages.],
  [#link("../ship/navigating.typ")[Single-page and single-file output]],

  [`prune`],
  [Whether output this build did not produce is deleted, and what is spared.],
  [#link("reference.typ")[reference]],

  [`cache`],
  [Where incremental build state lives.],
  [#link("../build/incremental.typ")[incremental builds]],

  [`headers`],
  [What a host is told about the built files, `Cache-Control` included.],
  [#link("../ship/hosts/static-hosts.typ")[static hosts]],

  [`typst`],
  [Compiler features, `sys.inputs`, fonts, package registry.],
  [#link("../lookup/context.typ")[build metadata]],

  [`client`],
  [Constants handed to client JavaScript.],
  [#link("../lookup/js-modules.typ")[JS modules]],

  [`hooks`],
  [External commands run around the build.],
  [#link("../build/hooks.typ")[build hooks]],

  [`announce`],
  [Where the site announces its own metadata.],
  [#link("../ship/announce.typ")[announcing]],

  [`deploy`],
  [Where `baudelaire deploy` uploads the built site.],
  [#link("../ship/deploy.typ")[deploying]],

  [`serve`],
  [The dev server: port, watching, editor.],
  [#link("../build/preview.typ")[dev server & preview]],

  [`profiles`],
  [Named overlays applied with `--profile`.],
  [#link("profiles.typ")[profiles & environment]],
)

Every key, with its value shape and what it does, is in the
#link("reference.typ")[config reference]. `baudelaire reference assets.images`
prints one subtree of the same thing in the terminal.

The enclosing block is what gives a name its meaning. `paths { assets }` is the
directory your stylesheets are read from; the top-level `assets` block is the
pipeline that processes them.

== What a build may read

Typst opens project files on its own: `read()`, `yaml()`, `csv()`, `image()`,
`#import`. A build lets it open the directories `paths` names (content,
templates, assets, static), the generated `/.baudelaire/site/` modules, the theme,
files `paths { sources }` and entity `sources` declare, and whatever matches a
glob in `paths { include }`. Anything else is refused with the path and this key
in the message:

```kdl
paths {
  include "data/**/*.csv" "icons/**/*.svg"
}
```

```typ
#let rows = csv("/data/releases.csv")   // needs the `include` above
```

The list is one for the whole build because a theme template and your own page
call the same functions, and typst cannot tell them apart. Without it, a theme
you installed could `read("/.env")` and print the result into a page. A theme
cannot widen the list: `paths` is a section only `config.kdl` may set.

A stylesheet `@use` and a script `import` are held to the same list: they read
the asset directories and the theme's assets, and a file elsewhere in the project
needs a glob in `paths { include }`. That includes packages a script imports
from `node_modules`:

```kdl
paths {
  include "node_modules/**"
}
```

The bundler applies only the `tsconfig.json` that `assets { tsconfig }` names.
It no longer searches for one, since a search walks up past the project; a build
with one where the search used to find it warns with
`baudelaire::assets::unpinned_tsconfig`.

The dev server watches the same globs, so a listed file reloads the page that
reads it, and a file you forgot to list fails the build instead of silently not
reloading.

#callout(kind: "note")[
  This replaces `serve { include }`, which is now refused and names
  `paths { include }`.
]

== A block's presence is the switch

Writing a block turns its feature on. A block with nothing to configure can be
written bare:

```kdl
generate {
  llms
  robots {
    disallow "/drafts/"
  }
}
```

That writes both `llms.txt` and `robots.txt`. Delete the node and neither is
written.

#callout(kind: "note")[
  Only a block that has a switch to flip accepts the bare spelling. `paths` or
  `html` on their own configure nothing, so they are an error.
]

=== Turning one back off

You cannot always delete the node. A #link("profiles.typ")[profile] and a
theme's `theme.kdl` both overlay nodes onto a base, so they can set a key but
never remove one, and naming the block turns it on. Every block
of this kind takes `#false` on its own line:

```kdl
profiles {
  fast {
    check #false
    artifacts {
      cards #false
      pdf { pages #false }
    }
  }
}
```

`#true` is accepted too, and means what presence already meant.

`artifacts { bundles }` cannot be switched this way: it is on whenever it names
a target, so naming none turns it off.

Some blocks have a default setting, so they take a bare flag instead of a
presence switch, pointing whichever way the default does not:

```kdl
content {
  markdown #false   // `.md` files are pages by default; stop reading them
  drafts #true      // drafts are skipped by default; build them
}
```

Each is shorthand for the block's own flag key, and the keys differ:
`markdown #false` is `markdown { enabled #false }`, `drafts #true` is
`drafts { build #true }`. Write the long form when the block configures something
else too.

== Commenting a block out

`/-` in front of any node comments it out whole, settings intact:

```kdl
generate {
  sitemap #true

  /-search {
    index "terms"
    snippet 240
  }
}
```

Search is off, and turning it back on means deleting two characters. This works
with presence-as-a-switch: `/-llms` keeps the `llms { }` block you tuned without
writing the file.

== Hosting under a subdirectory

Give `url` a path and the whole site is served from it:

```kdl
url "https://user.github.io/project"
```

Links, assets, redirects and the search client all resolve under `/project`, and
the absolute URLs in the sitemap, feeds and canonical tags carry it. Only the
emitted URLs shift. The files on disk keep their plain layout
(`public/blog/index.html`, never `public/project/blog/index.html`), so the host
maps the path back for you. `baudelaire serve` previews under the same path, and
`--base-url` overrides it for one build.

#callout(kind: "note")[
  A root domain has no path, so nothing is prefixed. `search.json` and the
  `baudelaire:*` modules keep root-relative URLs either way; the bundled search
  client applies the base itself.
]

== Typos are errors

The parser knows every valid key, so a misspelling fails the build:

```text
unknown config key `prety`
  help: did you mean `pretty`?
        valid keys: `pretty`, `embed`, `meta`, `anchors`, ...
```

The suggestion is scoped to the block you are in, so a real key written at the
wrong level is caught too.
