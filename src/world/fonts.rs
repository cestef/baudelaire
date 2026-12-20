//! The fonts a compile may reach, and the order they are searched in.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst_kit::fonts::FontStore;

use crate::config::FontConfig;
use crate::graph::Hash;

/// The initializer a [`Fonts`] defers.
type Discover = Box<dyn FnOnce() -> FontStore + Send + Sync>;

/// The files under a site's own font directories, each with the hash of its
/// contents (`None` for one that could not be read), ordered because it is
/// hashed.
type Faces = std::collections::BTreeMap<PathBuf, Option<Hash>>;

/// Every face a compile can resolve a glyph to, discovered on first lookup so
/// a fully-cached rebuild never walks a font directory.
pub(super) struct Fonts {
    store: LazyLock<FontStore, Discover>,
    /// The site's own directories, resolved against the root, kept out of the
    /// initializer so [`Fonts::digest`] can read them without forcing the scan.
    dirs: Vec<PathBuf>,
    named: Vec<PathBuf>,
    /// What a face's path is recorded relative to, so the digest is the same
    /// after `mv site site2` and the warm manifest still hits.
    root: PathBuf,
}

impl Fonts {
    /// The store this site asks for, resolved against `root`, with nothing
    /// scanned yet.
    ///
    /// Searched most specific first: typst's bundled faces, then the ones the
    /// site ships, then the directories the environment names, then the
    /// machine's.
    pub(super) fn of(config: &FontConfig, root: &Path) -> Self {
        let dirs: Vec<PathBuf> = config.paths.iter().map(|dir| root.join(dir)).collect();
        let base = root.to_path_buf();
        let paths = dirs.clone();
        let named = Self::named();
        let listed = named.clone();
        let system = config.system;
        Self {
            dirs,
            named,
            root: base,
            store: LazyLock::new(Box::new(move || {
                let started = std::time::Instant::now();
                let mut fonts = FontStore::new();
                #[cfg(feature = "embedded-fonts")]
                fonts.extend(typst_kit::fonts::embedded());
                for dir in paths.iter().chain(&listed) {
                    fonts.extend(typst_kit::fonts::scan(dir));
                }
                if system {
                    fonts.extend(typst_kit::fonts::system());
                }
                tracing::debug!(
                    families = fonts.book().families().count(),
                    dirs = paths.len() + listed.len(),
                    system,
                    elapsed = ?started.elapsed(),
                    "fonts loaded"
                );
                fonts
            })),
        }
    }

    /// The directories `TYPST_FONT_PATHS` lists, the variable typst-cli reads
    /// and typix sets under Nix.
    ///
    /// Applied whether or not `fonts { system }` is on, as typst-cli applies
    /// `--font-path` alongside `--ignore-system-fonts`.
    fn named() -> Vec<PathBuf> {
        const PATHS: &str = "TYPST_FONT_PATHS";
        std::env::var_os(PATHS)
            .map(|list| {
                std::env::split_paths(&list)
                    .filter(|dir| !dir.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A fingerprint of the faces the site itself ships and of the
    /// directories the environment lists, or `None` when there are neither.
    ///
    /// A face is resolved by *name* out of a directory walk, never opened
    /// through [`World::file`](typst::World::file), so no page records reading
    /// one and nothing else invalidates a build when a face is replaced. A
    /// listed directory counts by path alone: walking a machine's font
    /// collection every build costs more than the miss it would catch, and a
    /// Nix store path changes with its contents anyway.
    pub(super) fn digest(&self) -> crate::error::Result<Option<Hash>> {
        if self.dirs.is_empty() && self.named.is_empty() {
            return Ok(None);
        }
        let mut faces = Faces::new();
        for dir in &self.dirs {
            self.walk(dir, &mut faces)?;
        }
        Ok(Some(Hash::of(&(faces, &self.named))))
    }

    /// Every font file under `dir`, recursively, keyed relative to the project
    /// root and carrying the hash of its contents (`None` for one removed while
    /// the walk ran).
    ///
    /// Walked through [`crate::fs::Walk`], which enters a directory once by
    /// canonical path: a site's font directory linking to an ancestor would
    /// otherwise recurse until the stack ran out.
    ///
    /// Only the extensions the scanner itself loads, so an editor's swap file
    /// or a `.DS_Store` beside a face does not invalidate the site.
    fn walk(&self, dir: &Path, into: &mut Faces) -> crate::error::Result<()> {
        const FACES: [&str; 4] = ["ttf", "ttc", "otf", "otc"];

        for path in crate::fs::Walk::new(dir).files()? {
            if !FACES
                .iter()
                .any(|ext| crate::config::Config::has_ext(&path, ext))
            {
                continue;
            }
            let digest = Hash::of_file(&path)?;
            let key = path.strip_prefix(&self.root).unwrap_or(&path).to_path_buf();
            into.insert(key, digest);
        }
        Ok(())
    }

    pub(super) fn book(&self) -> &LazyHash<FontBook> {
        self.store.book()
    }

    pub(super) fn font(&self, index: usize) -> Option<Font> {
        self.store.font(index)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::Fonts;
    use crate::config::FontConfig;

    fn fonts(root: &std::path::Path, dirs: &[&str]) -> Fonts {
        let config = FontConfig {
            paths: dirs.iter().map(PathBuf::from).collect(),
            system: false,
        };
        Fonts::of(&config, root)
    }

    #[test]
    fn a_site_shipping_no_faces_has_no_digest() {
        let root = tempfile::tempdir().expect("tempdir");
        assert!(fonts(root.path(), &[]).digest().unwrap().is_none());
    }

    #[test]
    fn replacing_a_face_changes_the_digest() {
        let root = tempfile::tempdir().expect("tempdir");
        let dir = root.path().join("faces");
        crate::fs::create_dir_all(dir.join("italic")).expect("mkdir");
        crate::fs::write(dir.join("regular.ttf"), b"one").expect("write");

        let before = fonts(root.path(), &["faces"]).digest().unwrap();
        assert!(before.is_some());

        crate::fs::write(dir.join("regular.ttf"), b"two").expect("write");
        let after = fonts(root.path(), &["faces"]).digest().unwrap();
        assert_ne!(before, after, "a face's contents are the fingerprint");

        crate::fs::write(dir.join("italic/slanted.ttf"), b"three").expect("write");
        assert_ne!(after, fonts(root.path(), &["faces"]).digest().unwrap());
    }

    /// The digest is folded into the site fingerprint, which `Config`'s own
    /// `Hash` leaves `root` out of so a warm manifest survives `mv site site2`.
    #[test]
    fn the_digest_does_not_depend_on_where_the_site_sits() {
        let write = |root: &std::path::Path| {
            let dir = root.join("faces");
            crate::fs::create_dir_all(&dir).expect("mkdir");
            crate::fs::write(dir.join("regular.ttf"), b"one").expect("write");
        };
        let here = tempfile::tempdir().expect("tempdir");
        let moved = tempfile::tempdir().expect("tempdir");
        write(here.path());
        write(moved.path());
        assert_eq!(
            fonts(here.path(), &["faces"]).digest().unwrap(),
            fonts(moved.path(), &["faces"]).digest().unwrap()
        );
    }

    /// A face is loaded by extension, so anything else living beside one is not
    /// a site input: an editor swap file used to cold-rebuild the whole site.
    #[test]
    fn a_file_that_is_not_a_face_is_not_fingerprinted() {
        let root = tempfile::tempdir().expect("tempdir");
        let dir = root.path().join("faces");
        crate::fs::create_dir_all(&dir).expect("mkdir");
        crate::fs::write(dir.join("regular.ttf"), b"one").expect("write");
        let before = fonts(root.path(), &["faces"]).digest().unwrap();

        crate::fs::write(dir.join(".DS_Store"), b"junk").expect("write");
        crate::fs::write(dir.join("notes.txt"), b"junk").expect("write");
        assert_eq!(before, fonts(root.path(), &["faces"]).digest().unwrap());
    }

    #[test]
    fn an_unchanged_directory_digests_the_same() {
        let root = tempfile::tempdir().expect("tempdir");
        crate::fs::create_dir_all(root.path().join("faces")).expect("mkdir");
        crate::fs::write(root.path().join("faces/a.ttf"), b"bytes").expect("write");

        let once = fonts(root.path(), &["faces"]).digest().unwrap();
        assert_eq!(once, fonts(root.path(), &["faces"]).digest().unwrap());
    }
}
