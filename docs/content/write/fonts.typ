#let frontmatter = (
  title: "Fonts",
  order: 7,
)
#import "/templates/theme.typ": callout

Typst resolves a glyph against the faces a build can see. By default those are its
own bundled ones and whatever is installed on the machine, so the output
depends on the machine: a page typeset in a face you have installed renders in a
fallback on CI, and the build still reports success.

To ship the faces with the site instead:

```kdl
typst {
  fonts {
    paths "assets/fonts"
    system #false
  }
}
```

#table(
  columns: 3,
  align: (left, left, left),
  table.header([Key], [Default], [Does]),
  [`paths`], [none], [Directories scanned recursively, relative to the project root.],
  [`system`], [on], [Also use the fonts installed on the machine.],
)

Search order runs from most specific to least: Typst's bundled faces, then your
`paths`, then the directories `TYPST_FONT_PATHS` lists, then the system's. A face
you ship therefore wins over a same-named one that happens to be installed.

`system #false` makes the build reproducible. With it off, a page can only
resolve to a bundled face or one in the project, so the same commit typesets the
same bytes on your laptop and on CI.

`TYPST_FONT_PATHS` is the variable `typst` itself reads, a `:`-separated list
(`;` on Windows). It applies whether `system` is on or off, which is how a Nix
build through typix hands fonts over. Changing the list rebuilds the site;
replacing a face inside a listed directory does not.

#callout(kind: "note")[
  A directory that is not there is an error before anything compiles. Scanning one
  yields no faces and says nothing, so a typo would otherwise show up only as a
  page silently typeset in a fallback.
]

The faces under `paths` are build inputs, so replacing one rebuilds the site: a
new cut of a face reaches the pages, the social cards and the PDFs together. Contents
count, not timestamps, so a fresh checkout on CI is not a cold build. A site
that names no directory is unaffected.

Use a face by naming it in Typst, as usual. The config only decides what can
be found:

```typ
#set text(font: "Inter")
```

#callout(kind: "warn")[
  Putting fonts under `assets/` means the pipeline also copies them to the output
  and a browser can fetch them, which is what you want for a webfont. A face you
  only typeset with (a PDF sidecar, a social card) is better kept outside the
  asset tree, so it is not published.
]
