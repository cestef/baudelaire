//! Sass sources: what makes a file one, and what it compiles to. Not a
//! [`Handler`](super::Handler) of its own, since what grass emits is a
//! stylesheet, owned end to end by [`Stylesheet`](super::css::Stylesheet).

use std::path::{Path, PathBuf};

use grass::{Options, OutputStyle};

use crate::config::Config;
use crate::error::{AssetError, Result};

use super::confine::{Confine, Refused};
use super::{Ctx, PathExt};

/// The Sass compiler over one file.
pub(super) struct Sass;

impl Sass {
    /// Whether `path` is a Sass source rather than a stylesheet already; grass
    /// picks between SCSS and the indented syntax off the path itself.
    pub(super) fn claims(path: &Path) -> bool {
        let ext = path.ext().to_ascii_lowercase();
        Config::SASS.contains(&ext.as_str())
    }

    /// The path a compiled source is served from: the same name, as CSS, which
    /// is the MIME type a `<link rel=stylesheet>` needs.
    pub(super) fn served(rel: &Path) -> PathBuf {
        rel.with_extension(Config::CSS)
    }

    /// Compile `file` to CSS, always expanded: minification is lightningcss's,
    /// one pass later.
    pub(super) fn compile(file: &Path, ctx: &Ctx) -> Result<String> {
        let reads = Reads {
            confine: ctx.confine,
            refused: Refused::default(),
        };
        let options = Options::default()
            .style(OutputStyle::Expanded)
            .load_paths(&ctx.roots)
            .fs(&reads);
        Ok(grass::from_path(file, &options).map_err(|e| {
            reads.refused.take().map_or_else(
                || AssetError::sass(file.display(), e),
                |path| AssetError::outside(path.display()),
            )
        })?)
    }
}

/// grass's own file system: every probe and read goes through the [`Confine`],
/// since grass takes an absolute or `../` `@use` as written, and panics on a
/// read that fails.
#[derive(Debug)]
struct Reads<'a> {
    confine: &'a Confine,
    refused: Refused,
}

impl grass::Fs for Reads<'_> {
    fn is_dir(&self, path: &Path) -> bool {
        self.confine.is_dir(path)
    }

    fn is_file(&self, path: &Path) -> bool {
        self.confine.is_file(path, &self.refused)
    }

    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.confine
            .read(path, &self.refused)
            .map_err(|why| std::io::Error::new(std::io::ErrorKind::PermissionDenied, why))
    }

    fn canonicalize(&self, path: &Path) -> std::io::Result<PathBuf> {
        self.confine.canonicalize(path)
    }
}

#[cfg(test)]
mod tests {
    use super::Sass;
    use std::path::{Path, PathBuf};

    #[test]
    fn a_sass_source_is_served_as_css() {
        assert_eq!(
            Sass::served(Path::new("css/app.scss")),
            PathBuf::from("css/app.css")
        );
        assert_eq!(
            Sass::served(Path::new("css/app.sass")),
            PathBuf::from("css/app.css")
        );
    }

    #[test]
    fn only_the_two_sass_extensions_are_claimed() {
        assert!(Sass::claims(Path::new("a.scss")));
        assert!(Sass::claims(Path::new("a.SASS")));
        assert!(!Sass::claims(Path::new("a.css")));
        assert!(!Sass::claims(Path::new("a.less")));
        assert!(!Sass::claims(Path::new("scss")));
    }
}
