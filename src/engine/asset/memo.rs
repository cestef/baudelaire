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

/// The processed-asset memo.
pub(in crate::engine) struct Memo {
    dir: PathBuf,
    /// Everything besides the source bytes that changes an asset's output.
    salt: Hash,
    enabled: bool,
}

impl Memo {
    pub(in crate::engine) fn new(config: &Config) -> Self {
        Self {
            dir: config.cache.dir.join("assets"),
            salt: Hash::of(&(&config.assets, config.asset_name(), Renderer::current())),
            enabled: config.cache.incremental,
        }
    }

    /// The key for `source`'s bytes at `rel`. `rel` is part of it because a
    /// handler may name its output after the path, not just the content.
    pub(in crate::engine) fn key(&self, bytes: &[u8], rel: &Path) -> Hash {
        Hash::of(&(Hash::of_bytes(bytes), rel, self.salt))
    }

    /// The stored outputs for `key`, when every blob it names is still present.
    pub(in crate::engine) fn get(&self, key: &Hash) -> Option<(Option<Vec<u8>>, Vec<Variant>)> {
        if !self.enabled {
            return None;
        }
        let json = crate::fs::read(self.entry(key)).ok()?;
        let rendered: Rendered = serde_json::from_slice(&json).ok()?;
        let primary = match rendered.primary {
            Some(blob) => Some(self.blob(&blob)?),
            None => None,
        };
        let variants = rendered
            .variants
            .into_iter()
            .map(|derived| {
                let bytes = match derived.blob {
                    Some(blob) => Some(self.blob(&blob)?),
                    None => None,
                };
                Some(Variant {
                    rel: derived.rel,
                    width: derived.width,
                    bytes,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some((primary, variants))
    }

    /// Record what `key` rendered to. Best-effort: a cache that cannot be
    /// written costs the next build the same work, nothing worse.
    ///
    /// A blob is staged and renamed, and a file whose bytes do not hash to its
    /// own name is rewritten rather than kept: an interrupted write is a miss
    /// once, not a key that misses forever.
    pub(in crate::engine) fn put(&self, key: &Hash, primary: Option<&[u8]>, variants: &[Variant]) {
        if !self.enabled {
            return;
        }
        let store = |bytes: &[u8]| {
            let hash = Hash::of_bytes(bytes);
            let path = self.object(&hash);
            if self.blob(&hash).is_none() {
                let _ = crate::fs::write_atomic(&path, bytes);
            }
            hash
        };
        let rendered = Rendered {
            primary: primary.map(store),
            variants: variants
                .iter()
                .map(|variant| Derived {
                    rel: variant.rel.clone(),
                    width: variant.width,
                    blob: variant.bytes.as_deref().map(store),
                })
                .collect(),
        };
        let Ok(json) = serde_json::to_vec(&rendered) else {
            return;
        };
        let _ = crate::fs::create_dir_all(&self.dir);
        let _ = crate::fs::write(self.entry(key), json);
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
    fn blob(&self, hash: &Hash) -> Option<Vec<u8>> {
        let bytes = crate::fs::read(self.object(hash)).ok()?;
        (Hash::of_bytes(&bytes) == *hash).then_some(bytes)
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

    /// A blob is content-addressed, so a torn one is a permanent miss unless
    /// the write that finds it replaces it: `put` used to skip any path that
    /// merely existed.
    #[test]
    fn a_torn_blob_is_rewritten_on_the_next_put() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let memo = memo(tmp.path());
        let key = Hash::of(&"a-key");
        memo.put(&key, Some(b"rendered"), &[]);
        assert_eq!(
            memo.get(&key).expect("stored").0.as_deref(),
            Some(b"rendered".as_slice())
        );

        let blob = memo.object(&Hash::of_bytes(b"rendered"));
        crate::fs::write(&blob, b"tor").expect("truncate");
        assert!(memo.get(&key).is_none(), "a torn blob reads as a miss");

        memo.put(&key, Some(b"rendered"), &[]);
        assert_eq!(
            memo.get(&key).expect("rewritten").0.as_deref(),
            Some(b"rendered".as_slice()),
            "the next build repaired it"
        );
    }
}
