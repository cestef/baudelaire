//! The build cache's content-addressed object store.
//!
//! Rendered HTML lives here, one file per distinct markup, named by its own
//! blake3 digest and sharded by the first two hex digits so no directory grows
//! unbounded.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::error::{FsError, Result};
use crate::graph::Hash;

/// The blob store under one cache directory.
pub(super) struct Objects {
    /// The cache directory the store sits under; the `objects/` segment and the
    /// shard beneath it are [`Hash::object`]'s to add.
    root: PathBuf,
    /// Blobs found on disk not matching their own content address, to be
    /// rewritten by [`Objects::write`] rather than left broken forever.
    corrupt: HashSet<Hash>,
}

impl Objects {
    pub(super) fn new(cache: &Path) -> Self {
        Self {
            root: cache.to_path_buf(),
            corrupt: HashSet::new(),
        }
    }

    /// The blob's contents, `None` when it is absent or does not match the
    /// address that names it, or the failure to read it.
    ///
    /// Anything but absent is remembered so the next [`Objects::write`]
    /// overwrites the file: it is still referenced and its path exists, so
    /// nothing else would ever rewrite it, and a file that cannot be written
    /// either fails that write loudly.
    pub(super) fn read(&mut self, blob: &Hash) -> std::result::Result<Option<String>, FsError> {
        match crate::fs::present(crate::fs::read_to_string(self.path(blob))) {
            Ok(None) => Ok(None),
            Ok(Some(html)) if Hash::of_bytes(html.as_bytes()) == *blob => Ok(Some(html)),
            Ok(Some(_)) => {
                self.corrupt.insert(*blob);
                Ok(None)
            }
            Err(error) => {
                self.corrupt.insert(*blob);
                Err(error)
            }
        }
    }

    /// Write every blob that is not already stored, in parallel; two pages
    /// sharing markup stage one write, keyed by path, so a duplicate cannot
    /// race itself.
    pub(super) fn write<'a>(
        &self,
        blobs: impl IntoIterator<Item = (&'a Hash, &'a str)>,
    ) -> Result<()> {
        let pending: BTreeMap<PathBuf, &str> = blobs
            .into_iter()
            .filter(|(blob, _)| self.stale(blob))
            .map(|(blob, contents)| (self.path(blob), contents))
            .collect();
        pending.par_iter().try_for_each(|(path, contents)| {
            if let Some(parent) = path.parent() {
                crate::fs::create_dir_all(parent)?;
            }
            Self::atomic(path, contents.as_bytes())
        })
    }

    /// Remove object files not in `live`; one another process removed first is
    /// already what was asked.
    pub(super) fn prune(&self, live: &HashSet<Hash>) -> std::result::Result<(), FsError> {
        let live: HashSet<String> = live.iter().map(Hash::hex).collect();
        let shards = crate::fs::present(crate::fs::read_dir(self.root.join(Hash::OBJECTS)))?;
        for shard in shards.into_iter().flatten() {
            for blob in crate::fs::present(crate::fs::read_dir(&shard))?
                .into_iter()
                .flatten()
            {
                let referenced = blob
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| live.contains(name));
                if !referenced {
                    crate::fs::present(crate::fs::remove_file(&blob))?;
                }
            }
        }
        Ok(())
    }

    /// Write `bytes` to `path` via a temporary sibling and a rename, so a
    /// reader only ever sees the complete file.
    ///
    /// A blob is written once per build, so the fixed `.tmp` suffix never races
    /// itself.
    pub(super) fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
        let tmp = path.with_extension("tmp");
        crate::fs::write(&tmp, bytes)?;
        Ok(crate::fs::rename(&tmp, path)?)
    }

    /// Whether a blob still has to be written: it is missing, the copy on disk
    /// was found corrupt this build, or it cannot be looked at, which the write
    /// then reports.
    fn stale(&self, blob: &Hash) -> bool {
        self.corrupt.contains(blob) || !matches!(crate::fs::exists(self.path(blob)), Ok(true))
    }

    /// Absolute path of a blob, laid out by [`Hash::object`].
    fn path(&self, blob: &Hash) -> PathBuf {
        blob.object(&self.root)
    }
}
