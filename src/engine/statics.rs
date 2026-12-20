//! Static passthrough: files copied verbatim from `config.static` into the
//! `dist` root. Runs before the asset pipeline and page writes, so a generated
//! file at the same output path wins.

use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::content::{Page, Verbatim};
use crate::engine::layers::Layers;
use crate::error::Result;
use crate::fs::Root;
use crate::theme::Theme;

/// Mirrors the static tree into `dist`, preserving its layout at the site root.
pub struct Static {
    /// Where static files are read from: the theme's tree beneath the project's,
    /// so a theme ships a `robots.txt` the site can replace.
    sources: Layers,
    dist: Root,
    /// The served asset directory and the tree the pipeline stages it in, as
    /// names under `dist`: a static file landing inside the former is written to
    /// the latter, or [`crate::engine::asset::Assets::publish`] would delete it.
    assets: (PathBuf, PathBuf),
}

/// The outcome of a static copy: files written this build and their byte size,
/// so an unchanged tree reports 0. `paths` lists every destination the static
/// tree owns, copied or skipped, so the prune pass keeps them.
#[derive(Default)]
pub struct Copied {
    pub count: usize,
    pub bytes: u64,
    pub paths: Vec<PathBuf>,
}

impl Static {
    /// A copy into `dist`, which is created when it is not there yet.
    pub fn new(config: &Config, theme: Option<&Theme>) -> Result<Self> {
        Ok(Self {
            sources: Layers::new(theme.map(Theme::statics).as_ref(), &config.paths.r#static)?,
            dist: Root::create(&config.paths.dist)?,
            assets: (
                PathBuf::from(config.asset_name()),
                PathBuf::from(config.asset_staging_name()),
            ),
        })
    }

    /// Copy every file under `src` to the same relative path under `dist`,
    /// skipping any already [`current`](Static::current). A missing `src` is
    /// not an error: the directory is optional.
    pub fn copy(&self) -> Result<Copied> {
        let mut out = Copied::default();
        for source in self.sources.files()? {
            self.place(&source.root, &source.rel, &source.rel, &mut out)?;
        }
        Ok(out)
    }

    /// Copy what each page's `verbatim` entries name to the same place beside
    /// its output, onto `out`.
    pub fn verbatim(&self, pages: &[Page], out: &mut Copied) -> Result<()> {
        for entry in pages
            .iter()
            .map(Verbatim::of)
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
        {
            let rel = entry
                .output
                .strip_prefix(self.dist.path())
                .unwrap_or(&entry.output);
            if let Some(name) = entry
                .source
                .is_file()
                .then(|| entry.source.file_name())
                .flatten()
            {
                let beside = entry
                    .source
                    .parent()
                    .filter(|dir| !dir.as_os_str().is_empty());
                let from = Root::open(beside.unwrap_or_else(|| Path::new(".")))?;
                self.place(&from, Path::new(name), rel, out)?;
                continue;
            }
            let from = Root::open(&entry.source)?;
            for inner in from.beneath().files()? {
                self.place(&from, &inner, &rel.join(&inner), out)?;
            }
        }
        Ok(())
    }

    /// Copy `src` from `from` to `rel` under `dist`, unless it is already
    /// [`current`](Static::current) there.
    fn place(&self, from: &Root, src: &Path, rel: &Path, out: &mut Copied) -> Result<()> {
        out.paths.push(self.dist.display(rel));
        let dst = self.destination(rel);
        if Self::current(from, src, &self.dist, &dst) {
            return Ok(());
        }
        if let Some(parent) = dst.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            self.dist.create_dir_all(parent)?;
        }
        from.copy(src, &self.dist, &dst)?;
        self.stamp(from, src, &dst);
        out.count += 1;
        out.bytes += from.metadata(src).map_or(0, |meta| meta.len());
        Ok(())
    }

    /// Where a static file at `rel` is written under `dist`: there, unless that
    /// falls inside the asset directory, which the pipeline replaces wholesale:
    /// those go to the staging tree and are published with it.
    fn destination(&self, rel: &Path) -> PathBuf {
        let (served, staging) = &self.assets;
        rel.strip_prefix(served)
            .map_or_else(|_| rel.to_path_buf(), |inside| staging.join(inside))
    }

    /// Whether `dst` in `into` already holds `src` verbatim: same size and the
    /// *same* mtime, which [`Static::stamp`] gave it when it was copied.
    /// Equality, not "no older": a same-size edit can leave the destination
    /// newer. Any error means copy.
    fn current(from: &Root, src: &Path, into: &Root, dst: &Path) -> bool {
        let (Ok(s), Ok(d)) = (from.metadata(src), into.metadata(dst)) else {
            return false;
        };
        s.len() == d.len() && matches!((s.modified(), d.modified()), (Ok(sm), Ok(dm)) if sm == dm)
    }

    /// Give `dst` the source's mtime, so [`Static::current`] can compare the two
    /// directly; a copy keeps permissions but not timestamps. Best-effort: a
    /// filesystem that refuses it costs a re-copy next build.
    fn stamp(&self, from: &Root, src: &Path, dst: &Path) {
        let Some(modified) = from
            .metadata(src)
            .ok()
            .and_then(|meta| meta.modified().ok())
        else {
            return;
        };
        let _ = self.dist.set_modified(dst, modified.into_std());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Static;
    use crate::fs::Root;

    fn roots(tmp: &tempfile::TempDir) -> (Root, Root) {
        std::fs::create_dir_all(tmp.path().join("src")).unwrap();
        std::fs::create_dir_all(tmp.path().join("out")).unwrap();
        (
            Root::open(tmp.path().join("src")).unwrap(),
            Root::open(tmp.path().join("out")).unwrap(),
        )
    }

    #[test]
    fn a_same_size_edit_is_copied_even_when_the_destination_is_newer() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = roots(&tmp);
        src.write("CNAME", b"a.example.com").unwrap();
        dst.write("CNAME", b"b.example.com").unwrap();
        let newer = src
            .metadata("CNAME")
            .unwrap()
            .modified()
            .unwrap()
            .into_std()
            + Duration::from_mins(1);
        dst.set_modified("CNAME", newer).unwrap();

        assert!(!Static::current(
            &src,
            "CNAME".as_ref(),
            &dst,
            "CNAME".as_ref()
        ));
    }

    #[test]
    fn a_stamped_copy_reads_as_current() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = roots(&tmp);
        src.write("CNAME", b"a.example.com").unwrap();
        src.copy("CNAME", &dst, "CNAME").unwrap();
        let seed = Static {
            sources: crate::engine::layers::Layers::new(None, tmp.path()).unwrap(),
            dist: Root::open(tmp.path().join("out")).unwrap(),
            assets: ("assets".into(), ".assets.staging".into()),
        };

        seed.stamp(&src, "CNAME".as_ref(), "CNAME".as_ref());
        assert!(Static::current(
            &src,
            "CNAME".as_ref(),
            &dst,
            "CNAME".as_ref()
        ));

        src.write("CNAME", b"b.example.com").unwrap();
        assert!(!Static::current(
            &src,
            "CNAME".as_ref(),
            &dst,
            "CNAME".as_ref()
        ));
    }

    #[test]
    fn a_missing_destination_is_never_current() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = roots(&tmp);
        src.write("robots.txt", b"x").unwrap();
        assert!(!Static::current(
            &src,
            "robots.txt".as_ref(),
            &dst,
            "absent.txt".as_ref()
        ));
    }

    #[test]
    #[cfg(unix)]
    fn a_source_linking_out_of_its_root_is_not_copied() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = roots(&tmp);
        std::fs::write(tmp.path().join("secret"), "s3cret").unwrap();
        std::os::unix::fs::symlink(tmp.path().join("secret"), tmp.path().join("src/leak")).unwrap();

        let refused = src.copy("leak", &dst, "leak").unwrap_err();

        assert!(refused.escaped(), "{refused}");
        assert!(!dst.exists("leak"));
    }
}
