//! Cross-build memo for the bytes a pure handler ([`super::Handler::pure`])
//! produced, keyed by its source bytes and the config.
//!
//! Layout under the cache directory:
//!
//! ```text
//! assets/<key>.json          # what one source rendered to
//! assets/objects/ab/abcd..   # the bytes, content-addressed and shared
//! ```

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::error::{Artifact, Result, SerializeError};
use crate::graph::{Hash, Renderer};

use super::Variant;

/// What one source file rendered to: its primary output and any variants.
#[derive(Debug, Serialize, Deserialize)]
pub(in crate::engine) struct Rendered {
    /// The handler's primary output, absent for a file it emits nothing for.
    primary: Option<Hash>,
    variants: Vec<Derived>,
}

/// One responsive candidate, its bytes stored under `blob` (absent when the
/// variant reuses the primary output's bytes).
#[derive(Debug, Serialize, Deserialize)]
struct Derived {
    rel: PathBuf,
    width: u32,
    blob: Option<Hash>,
}

/// A memo hit: the primary output and the variants.
pub(in crate::engine) type Stored = (Option<Vec<u8>>, Vec<Variant>);

/// The processed-asset memo.
pub(in crate::engine) struct Memo {
    dir: PathBuf,
    /// Everything besides the source bytes that changes an asset's output.
    salt: Hash,
    enabled: bool,
    /// Writes that failed after the output they would speed up was produced,
    /// for the owner to report.
    unsaved: parking_lot::Mutex<Vec<crate::error::BaudelaireErrorKind>>,
}

impl Memo {
    pub(in crate::engine) fn new(config: &Config) -> Self {
        Self {
            dir: config.cache.dir.join("assets"),
            salt: Hash::of(&(&config.assets, config.asset_name(), Renderer::current())),
            enabled: config.cache.incremental,
            unsaved: parking_lot::Mutex::default(),
        }
    }

    /// The writes that failed since the last call.
    pub(in crate::engine) fn unsaved(&self) -> Vec<crate::error::BaudelaireErrorKind> {
        std::mem::take(&mut *self.unsaved.lock())
    }

    /// Store what `key` rendered to; a failure is kept for [`Memo::unsaved`],
    /// since the output it would speed up next time is already right.
    pub(in crate::engine) fn put(&self, key: &Hash, primary: Option<&[u8]>, variants: &[Variant]) {
        if let Err(error) = self.write(key, primary, variants) {
            self.unsaved.lock().push(error);
        }
    }

    /// The key for `source`'s bytes at `rel`. `rel` is part of it because a
    /// handler may name its output after the path, not just the content.
    pub(in crate::engine) fn key(&self, bytes: &[u8], rel: &Path) -> Hash {
        Hash::of(&(Hash::of_bytes(bytes), rel, self.salt))
    }

    /// The stored outputs for `key`, when every blob it names is still present.
    ///
    /// A missing or torn entry is a miss; an entry that cannot be read for any
    /// other reason is an error.
    pub(in crate::engine) fn get(&self, key: &Hash) -> Result<Option<Stored>> {
        if !self.enabled {
            return Ok(None);
        }
        let Some(json) = crate::fs::present(crate::fs::read(self.entry(key)))? else {
            return Ok(None);
        };
        let Ok(rendered) = serde_json::from_slice::<Rendered>(&json) else {
            return Ok(None);
        };
        let primary = match rendered.primary {
            Some(blob) => match self.blob(&blob)? {
                Some(bytes) => Some(bytes),
                None => return Ok(None),
            },
            None => None,
        };
        let mut variants = Vec::new();
        for derived in rendered.variants {
            let bytes = match derived.blob {
                Some(blob) => match self.blob(&blob)? {
                    Some(bytes) => Some(bytes),
                    None => return Ok(None),
                },
                None => None,
            };
            variants.push(Variant {
                rel: derived.rel,
                width: derived.width,
                bytes,
            });
        }
        Ok(Some((primary, variants)))
    }

    /// Record what `key` rendered to.
    ///
    /// A blob is staged and renamed, and a file whose bytes do not hash to its
    /// own name is rewritten rather than kept: an interrupted write is a miss
    /// once, not a key that misses forever.
    fn write(&self, key: &Hash, primary: Option<&[u8]>, variants: &[Variant]) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let store = |bytes: &[u8]| -> Result<Hash> {
            let hash = Hash::of_bytes(bytes);
            if self.blob(&hash)?.is_none() {
                crate::fs::write_atomic(self.object(&hash), bytes)?;
            }
            Ok(hash)
        };
        let rendered = Rendered {
            primary: primary.map(store).transpose()?,
            variants: variants
                .iter()
                .map(|variant| {
                    Ok(Derived {
                        rel: variant.rel.clone(),
                        width: variant.width,
                        blob: variant.bytes.as_deref().map(store).transpose()?,
                    })
                })
                .collect::<Result<_>>()?,
        };
        let json =
            serde_json::to_vec(&rendered).map_err(|e| SerializeError::new(Artifact::Cache, e))?;
        Ok(crate::fs::write_all(self.entry(key), json)?)
    }

    fn entry(&self, key: &Hash) -> PathBuf {
        self.dir.join(format!("{}.json", key.hex()))
    }

    /// Content-addressed blob path, in [`Hash::object`]'s layout, which the
    /// page store shares: two stores that disagree about it are a `clean` that
    /// walks one and not the other.
    fn object(&self, blob: &Hash) -> PathBuf {
        blob.object(&self.dir)
    }

    /// A blob's bytes, verified against the name that claims their hash so a
    /// torn write is a miss rather than a corrupt asset.
    fn blob(&self, hash: &Hash) -> Result<Option<Vec<u8>>> {
        let bytes = crate::fs::present(crate::fs::read(self.object(hash)))?;
        Ok(bytes.filter(|bytes| Hash::of_bytes(bytes) == *hash))
    }
}

#[cfg(test)]
mod tests {
    use super::Memo;
    use crate::config::Config;
    use crate::graph::Hash;

    fn memo(dir: &std::path::Path) -> Memo {
        let mut config = Config::default();
        config.cache.dir = dir.join(".baudelaire/cache");
        config.cache.incremental = true;
        Memo::new(&config)
    }

    #[test]
    fn a_put_that_cannot_write_is_kept_for_the_caller_to_warn() {
        let tmp = tempfile::tempdir().expect("tempdir");
        crate::fs::create_dir_all(tmp.path().join(".baudelaire")).expect("mkdir");
        crate::fs::write(tmp.path().join(".baudelaire/cache"), "a file").expect("block");
        let memo = memo(tmp.path());

        memo.put(&Hash::of(&"a-key"), Some(b"rendered"), &[]);

        assert_eq!(memo.unsaved().len(), 1);
        assert!(memo.unsaved().is_empty(), "taken once");
    }

    #[test]
    fn an_absent_entry_is_a_silent_miss() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let memo = memo(tmp.path());

        assert!(
            memo.get(&Hash::of(&"never-stored"))
                .expect("a miss")
                .is_none()
        );
    }

    #[test]
    fn an_entry_that_cannot_be_read_is_an_error() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let memo = memo(tmp.path());
        let key = Hash::of(&"unreadable");
        crate::fs::create_dir_all(memo.entry(&key)).expect("a directory where the entry goes");

        assert!(memo.get(&key).is_err());
    }

    /// A blob is content-addressed, so a torn one is a permanent miss unless
    /// the write that finds it replaces it: `put` used to skip any path that
    /// merely existed.
    #[test]
    fn a_torn_blob_is_rewritten_on_the_next_put() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let memo = memo(tmp.path());
        let key = Hash::of(&"a-key");
        memo.put(&key, Some(b"rendered"), &[]);
        assert!(memo.unsaved().is_empty());
        assert_eq!(
            memo.get(&key).expect("read").expect("stored").0.as_deref(),
            Some(b"rendered".as_slice())
        );

        let blob = memo.object(&Hash::of_bytes(b"rendered"));
        crate::fs::write(&blob, b"tor").expect("truncate");
        assert!(
            memo.get(&key).expect("read").is_none(),
            "a torn blob reads as a miss"
        );

        memo.put(&key, Some(b"rendered"), &[]);
        assert!(memo.unsaved().is_empty());
        assert_eq!(
            memo.get(&key)
                .expect("read")
                .expect("rewritten")
                .0
                .as_deref(),
            Some(b"rendered".as_slice()),
            "the next build repaired it"
        );
    }
}
