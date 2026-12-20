//! Vendoring a fetched theme: writing it into the project, recording which
//! bytes were ours, and telling the two apart ever after.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::source::{Fetched, Origin};
use crate::error::{Result, ThemeError};
use crate::fs::{Contained, Root};
use crate::graph::Hash;

/// What one file of an installed theme is, compared against the copy that was
/// written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Byte-identical to what was installed: safe to replace or delete.
    Pristine,
    /// Present and changed since it was installed: the author's, not ours.
    Edited,
    /// Recorded as installed and no longer on disk, so neither `update` nor
    /// `remove` puts it back.
    Gone,
    /// In the fetched theme and absent from this copy: a file this version
    /// adds.
    Added,
    /// In the fetched theme, here, and never ours: `update` replaces it only
    /// under `force` and `remove` never deletes it.
    Yours,
    /// Named by the record with a path that would leave the theme directory, so
    /// nothing on disk is read for it and nothing is ever deleted.
    Foreign,
}

pub struct Tracked {
    /// Relative to the theme directory.
    pub rel: PathBuf,
    pub state: State,
}

/// The record an install leaves inside a theme directory, answering which of
/// these files are still ours: what lets `update` replace the ones you have not
/// touched and `remove` refuse to delete work.
#[derive(Debug, Serialize, Deserialize)]
pub struct Lock {
    pub theme: String,
    /// Absent in a record written before a theme could come from anywhere but
    /// the binary: see [`Lock::origin`].
    origin: Option<Origin>,
    pub baudelaire: String,
    /// Relative path to the digest baudelaire's own copy of the file has.
    files: BTreeMap<String, String>,
}

impl Lock {
    pub const FILE: &'static str = ".baudelaire-lock.json";

    /// `None` for a theme nothing installed, which every reader treats as
    /// "every file is the author's".
    pub fn read(root: &Root) -> Result<Option<Self>> {
        let Some(bytes) =
            crate::fs::present(root.read(Self::FILE)).map_err(ThemeError::confined)?
        else {
            return Ok(None);
        };
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|why| ThemeError::record(&root.display(Self::FILE), why).into())
    }

    /// The copy at `dir` and the record it holds, `None` for a directory with
    /// neither.
    pub fn at(dir: &Path) -> Result<Option<(Root, Self)>> {
        let Some(opened) = crate::fs::present(Root::open(dir)).map_err(ThemeError::confined)?
        else {
            return Ok(None);
        };
        Ok(Self::read(&opened)?.map(|lock| (opened, lock)))
    }

    /// A record with no origin was written when the only source was the binary,
    /// and named that shipped theme in `theme`.
    pub fn origin(&self) -> Origin {
        self.origin.clone().unwrap_or_else(|| Origin::Bundled {
            name: self.theme.clone(),
        })
    }

    /// What each file the record claims is now, judged against the disk alone
    /// so that reporting on a copy never fetches anything.
    pub fn state(&self, root: &Root) -> Result<Vec<Tracked>> {
        let mut tracked = Vec::new();
        for (rel, digest) in &self.files {
            let Some(inside) = Contained::new(rel) else {
                tracked.push(Tracked {
                    rel: PathBuf::from(rel),
                    state: State::Foreign,
                });
                continue;
            };
            let state = match root.read(inside.path()) {
                Err(error) if error.escaped() => State::Foreign,
                Err(error) if error.absent() => State::Gone,
                Err(error) if error.kind() == std::io::ErrorKind::IsADirectory => State::Edited,
                Err(error) => return Err(ThemeError::confined(error)),
                Ok(bytes) if Hash::of_bytes(&bytes).hex() == *digest => State::Pristine,
                Ok(_) => State::Edited,
            };
            tracked.push(Tracked {
                rel: inside.path().to_owned(),
                state,
            });
        }
        tracked.sort_by(|a, b| a.rel.cmp(&b.rel));
        Ok(tracked)
    }

    fn claims(&self, rel: &Path) -> bool {
        self.files.contains_key(&rel.to_string_lossy().into_owned())
    }

    /// Files still ours go, anything edited stays unless `force`, and anything
    /// never ours stays at any force.
    ///
    /// The record goes only when nothing it tracks is left, so a `remove` that
    /// kept your edits can still be finished with `--force` later.
    pub fn uninstall(dir: &Path, force: bool) -> Result<Vec<Tracked>> {
        let not_installed = || ThemeError::not_installed(&dir.display().to_string());
        let root = match Root::open(dir) {
            Err(error) if error.absent() => {
                return Err(not_installed().into());
            }
            other => other.map_err(ThemeError::confined)?,
        };
        let Some(lock) = Self::read(&root)? else {
            return Err(ThemeError::not_installed(&root.path().display().to_string()).into());
        };
        let tracked = lock.state(&root)?;
        let mut kept = false;
        for file in &tracked {
            let remove = match file.state {
                State::Pristine => true,
                State::Edited => force,
                State::Gone | State::Added | State::Yours | State::Foreign => false,
            };
            if remove {
                root.remove_file(&file.rel).map_err(ThemeError::confined)?;
            } else {
                kept |= file.state == State::Edited;
            }
        }
        if !kept {
            root.remove_file(Self::FILE).map_err(ThemeError::confined)?;
            Self::prune(&root, dir)?;
        }
        Ok(tracked)
    }

    /// Drop the directories an uninstall emptied, then the theme's own entry;
    /// [`Beneath`](crate::fs::Beneath) lists them children before parents,
    /// which is the order they can go in.
    ///
    /// The theme's directory is removed as an entry of its parent, never
    /// through its own handle, so a theme directory that is a link loses
    /// neither the link nor what it points at.
    fn prune(root: &Root, dir: &Path) -> Result<()> {
        for sub in &root.beneath().tree()?.dirs {
            root.remove_empty_dir(sub).map_err(ThemeError::confined)?;
        }
        let Some(name) = dir.file_name() else {
            return Ok(());
        };
        let parent = dir
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        Root::open(parent)?
            .remove_empty_dir(name)
            .map_err(ThemeError::confined)
    }

    /// The files an installed copy holds, whatever its record claims, for a
    /// report on a theme this binary cannot fetch.
    pub fn present(root: &Root) -> Result<BTreeSet<PathBuf>> {
        Ok(root
            .beneath()
            .files()?
            .into_iter()
            .filter(|rel| rel != Path::new(Self::FILE))
            .collect())
    }
}

impl Fetched {
    /// Files already there are skipped, since an existing file is the author's
    /// and a second install must not silently undo an edit.
    pub fn install(&self, root: &Root) -> Result<Vec<PathBuf>> {
        let mut written = Vec::new();
        for (rel, contents) in &self.files {
            let inside = Self::inside(root, rel)?;
            if root.exists(inside).map_err(ThemeError::confined)? {
                continue;
            }
            Self::place(root, inside, contents)?;
            written.push(rel.clone());
        }
        self.claim(root, &written)?;
        Ok(written)
    }

    /// Bring an installed copy up to this fetch, replacing only what the
    /// [`Lock`] still calls ours; `force` replaces the edited ones too, and a
    /// copy with no lock is entirely yours.
    pub fn update(&self, root: &Root, force: bool) -> Result<Vec<Tracked>> {
        let tracked = self.state(root, Lock::read(root)?.as_ref())?;
        let mut written = Vec::new();
        for file in &tracked {
            let Some(contents) = self.files.get(&file.rel) else {
                continue;
            };
            let replace = match file.state {
                State::Pristine | State::Added => true,
                State::Edited | State::Yours => force,
                State::Gone | State::Foreign => false,
            };
            if replace {
                Self::place(root, Self::inside(root, &file.rel)?, contents)?;
                written.push(file.rel.clone());
            }
        }
        self.claim(root, &written)?;
        Ok(tracked)
    }

    /// What each of this copy's files is, the theme's own list included; being
    /// on disk is what tells a file this version adds from one already there.
    ///
    /// A copy with no record is entirely the author's, so every file of it
    /// reads as edited.
    pub fn state(&self, root: &Root, lock: Option<&Lock>) -> Result<Vec<Tracked>> {
        let Some(lock) = lock else {
            return Ok(self
                .paths()
                .map(|rel| Tracked {
                    rel: rel.to_path_buf(),
                    state: State::Edited,
                })
                .collect());
        };
        let mut tracked = lock.state(root)?;
        for rel in self.paths().filter(|rel| !lock.claims(rel)) {
            tracked.push(Tracked {
                rel: rel.to_path_buf(),
                state: if root.exists(rel).map_err(ThemeError::confined)? {
                    State::Yours
                } else {
                    State::Added
                },
            });
        }
        tracked.sort_by(|a, b| a.rel.cmp(&b.rel));
        Ok(tracked)
    }

    /// Record the files a run just wrote as ours, digesting the bytes that were
    /// fetched and never what is on disk.
    ///
    /// Digesting the disk would claim a file kept *because* it was edited, and
    /// the next `update` would overwrite the author's work as `Pristine`.
    fn claim(&self, root: &Root, written: &[PathBuf]) -> Result<()> {
        let previous = Lock::read(root)?.filter(|lock| lock.theme == self.name);
        if written.is_empty() && previous.is_none() {
            return Ok(());
        }
        let mut files = previous
            .as_ref()
            .map_or_else(BTreeMap::new, |lock| lock.files.clone());
        files.extend(written.iter().filter_map(|rel| {
            let contents = self.files.get(rel)?;
            Some((
                rel.to_string_lossy().into_owned(),
                Hash::of_bytes(contents).hex(),
            ))
        }));
        let lock = Lock {
            theme: self.name.clone(),
            origin: Some(self.origin.clone()),
            baudelaire: if written.is_empty() {
                previous.map_or_else(|| crate::VERSION.to_owned(), |lock| lock.baudelaire)
            } else {
                crate::VERSION.to_owned()
            },
            files,
        };
        let json = serde_json::to_vec_pretty(&lock)
            .map_err(|why| ThemeError::lock(root.display(Lock::FILE).display(), why))?;
        root.write(Lock::FILE, json).map_err(ThemeError::confined)
    }

    fn inside<'a>(root: &Root, rel: &'a Path) -> Result<&'a Path> {
        Contained::new(rel)
            .map(|inside| inside.path())
            .ok_or_else(|| ThemeError::linked(root.display(rel).display()).into())
    }

    fn place(root: &Root, rel: &Path, bytes: &[u8]) -> Result<()> {
        root.write_all(rel, bytes).map_err(ThemeError::confined)
    }
}

#[cfg(test)]
mod tests {
    use super::{Lock, State};
    use crate::fs::Root;
    use crate::theme::Bundled;

    fn at(dir: &std::path::Path) -> Root {
        Root::create(dir).expect("root")
    }

    fn albatros() -> crate::theme::Fetched {
        Bundled::find("albatros").expect("shipped").fetched()
    }

    /// A file kept *because* it was edited is still the author's on the next
    #[test]
    fn a_lock_that_does_not_parse_is_named_not_ignored() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("albatros");
        albatros().install(&at(&dir)).expect("install");
        crate::fs::write(dir.join(Lock::FILE), "{ not json").expect("corrupt");

        let error = Lock::read(&at(&dir)).expect_err("a corrupt record is an error");

        assert!(matches!(
            error,
            crate::error::BaudelaireErrorKind::Theme(crate::error::ThemeError::Record { .. })
        ));
    }

    #[test]
    fn a_directory_where_a_tracked_file_was_is_the_authors() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("albatros");
        let theme = albatros();
        theme.install(&at(&dir)).expect("install");
        crate::fs::remove_file(dir.join("assets/style.css")).expect("remove");
        crate::fs::create_dir_all(dir.join("assets/style.css")).expect("mkdir");

        let root = at(&dir);
        let lock = Lock::read(&root).expect("read").expect("recorded");
        let tracked = theme.state(&root, Some(&lock)).expect("state");

        assert!(
            tracked
                .iter()
                .any(|t| t.rel.as_os_str() == "assets/style.css" && t.state == State::Edited)
        );
    }

    /// update.
    #[test]
    fn a_second_update_still_keeps_an_edit() {
        const MINE: &[u8] = b"/* mine */\n";
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("albatros");
        let theme = albatros();
        theme.install(&at(&dir)).expect("install");

        let style = dir.join("assets/style.css");
        crate::fs::write(&style, MINE).expect("edit");
        for run in 1..=2 {
            theme.update(&at(&dir), false).expect("update");
            assert_eq!(
                crate::fs::read(&style).expect("read"),
                MINE,
                "update {run} took the edit"
            );
        }
    }

    /// A directory inside the copy that was swapped for a link elsewhere must
    /// not turn an update into a write, or a remove into a delete, out there.
    #[test]
    #[cfg(unix)]
    fn removing_a_linked_theme_keeps_the_link_and_its_target() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let checkout = tmp.path().join("checkout");
        let dir = tmp.path().join("themes/albatros");
        albatros().install(&at(&checkout)).expect("install");
        crate::fs::create_dir_all(tmp.path().join("themes")).expect("mkdir");
        crate::fs::symlink(&checkout, &dir).expect("link");

        Lock::uninstall(&dir, true).expect("remove");

        assert!(
            crate::fs::is_dir(&checkout).unwrap(),
            "the link's target is not the theme's to delete"
        );
        assert!(crate::fs::is_symlink(&dir).unwrap());
    }

    #[test]
    #[cfg(unix)]
    fn a_symlinked_directory_is_never_written_or_deleted_through() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("albatros");
        let outside = tmp.path().join("outside");
        crate::fs::create_dir_all(&outside).expect("mkdir");
        let theme = albatros();
        theme.install(&at(&dir)).expect("install");

        let victim = outside.join("style.css");
        crate::fs::write(&victim, b"precious").expect("write");
        crate::fs::remove_dir_all(dir.join("assets")).expect("rm assets");
        crate::fs::symlink(&outside, dir.join("assets")).expect("link");

        theme.update(&at(&dir), true).expect("update");
        Lock::uninstall(&dir, true).expect("remove");

        assert_eq!(crate::fs::read(&victim).expect("read"), b"precious");
        assert_eq!(crate::fs::read_dir(&outside).expect("ls").len(), 1);
    }

    /// A file already there when the install ran was never ours, so the record
    /// must not claim it at any force.
    #[test]
    fn an_install_does_not_claim_a_file_it_found() {
        const MINE: &[u8] = b"/* mine */\n";
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("albatros");
        crate::fs::create_dir_all(dir.join("assets")).expect("mkdir");
        let style = dir.join("assets/style.css");
        crate::fs::write(&style, MINE).expect("write");

        let theme = albatros();
        theme.install(&at(&dir)).expect("install");
        let tracked = theme.update(&at(&dir), false).expect("update");
        assert_eq!(crate::fs::read(&style).expect("read"), MINE);
        assert!(
            tracked
                .iter()
                .any(|file| file.rel == *"assets/style.css" && file.state == State::Yours),
            "a found file is the author's, not a file this version adds"
        );

        Lock::uninstall(&dir, true).expect("remove");
        assert_eq!(crate::fs::read(&style).expect("read"), MINE);
    }

    /// A second `add` writes no file, so it must record none either.
    #[test]
    fn a_stray_add_does_not_disown_an_older_install() {
        const OLD: &[u8] = b"/* the 0.0.9 stylesheet */\n";
        let rel = "assets/style.css";
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("albatros");
        let theme = albatros();
        theme.install(&at(&dir)).expect("install");

        age(&dir, rel, OLD, Some("0.0.9"));

        assert_eq!(theme.install(&at(&dir)).expect("second add").len(), 0);
        let lock = Lock::read(&at(&dir)).expect("read").expect("lock");
        assert_eq!(
            lock.baudelaire, "0.0.9",
            "a run that wrote nothing restamped"
        );
        assert!(
            lock.state(&at(&dir))
                .expect("state")
                .iter()
                .any(|file| file.rel == *rel && file.state == State::Pristine),
            "an untouched older file read as the author's"
        );
        theme.update(&at(&dir), false).expect("update");
        assert_ne!(crate::fs::read(dir.join(rel)).expect("read"), OLD);
    }

    #[test]
    fn an_update_rewrites_a_file_the_record_still_claims() {
        const OLD: &[u8] = b"// an older page.typ\n";
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("albatros");
        let theme = albatros();
        theme.install(&at(&dir)).expect("install");

        let rel = "templates/page.typ";
        age(&dir, rel, OLD, None);
        theme.update(&at(&dir), false).expect("update");
        assert_ne!(crate::fs::read(dir.join(rel)).expect("read"), OLD);
    }

    #[test]
    fn a_record_without_an_origin_is_a_shipped_theme() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("albatros");
        albatros().install(&at(&dir)).expect("install");

        let mut lock = Lock::read(&at(&dir)).expect("read").expect("lock");
        lock.origin = None;
        write(&dir, &lock);

        let origin = Lock::read(&at(&dir)).expect("read").expect("lock").origin();
        assert_eq!(
            origin,
            crate::theme::Origin::Bundled {
                name: "albatros".to_owned()
            }
        );
    }

    /// The record ships inside the theme, so a hostile archive writes it: a
    /// path climbing out of the theme directory is read for nothing and deleted
    /// at no force.
    #[test]
    fn a_record_naming_a_path_outside_the_theme_deletes_nothing() {
        const THEIRS: &[u8] = b"not the theme's\n";
        let tmp = tempfile::tempdir().expect("tempdir");
        let outside = tmp.path().join("secret");
        crate::fs::write(&outside, THEIRS).expect("write");

        let dir = tmp.path().join("albatros");
        albatros().install(&at(&dir)).expect("install");
        let mut lock = Lock::read(&at(&dir)).expect("read").expect("lock");
        lock.files.insert(
            "../secret".to_owned(),
            crate::graph::Hash::of_bytes(THEIRS).hex(),
        );
        write(&dir, &lock);

        let lock = Lock::read(&at(&dir)).expect("read").expect("lock");
        assert!(
            lock.state(&at(&dir))
                .expect("state")
                .iter()
                .any(|file| file.rel == *"../secret" && file.state == State::Foreign),
            "a climbing path is judged without reading it"
        );

        Lock::uninstall(&dir, true).expect("remove");
        assert_eq!(crate::fs::read(&outside).expect("read"), THEIRS);
    }

    /// What an earlier baudelaire's install leaves behind.
    fn age(dir: &std::path::Path, rel: &str, contents: &[u8], version: Option<&str>) {
        crate::fs::write(dir.join(rel), contents).expect("age");
        let mut lock = Lock::read(&at(dir)).expect("read").expect("lock");
        lock.files
            .insert(rel.to_owned(), crate::graph::Hash::of_bytes(contents).hex());
        if let Some(version) = version {
            lock.baudelaire = version.to_owned();
        }
        write(dir, &lock);
    }

    fn write(dir: &std::path::Path, lock: &Lock) {
        crate::fs::write(
            dir.join(Lock::FILE),
            serde_json::to_vec(lock).expect("json"),
        )
        .expect("record");
    }
}
