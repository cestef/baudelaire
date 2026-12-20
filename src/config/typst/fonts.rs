//! `typst { fonts { } }`: where a compile looks for glyphs.

use std::path::PathBuf;

use dispatch_derive::Table;

use crate::config::dispatch::{Block, Section};
use crate::config::vocab::rule;

/// The font sources a compile may reach.
#[derive(Debug, Clone, Hash, Table)]
pub struct FontConfig {
    /// Directories scanned recursively for fonts, searched before the system's own.
    ///
    /// Relative to the project root, so a face a site ships wins over a
    /// same-named one that happens to be installed.
    #[key(paths)]
    pub paths: Vec<PathBuf>,

    /// Also use the fonts installed on the machine.
    ///
    /// Off, a build sees only typst's own bundled faces, whatever `paths`
    /// names, and the directories `TYPST_FONT_PATHS` lists.
    #[key(flag)]
    pub system: bool,
}

impl FontConfig {
    /// The first declared directory that is not one, resolved against `root`.
    /// A scan of a path that is not there yields no faces and says nothing, so
    /// the caller must turn this into an error before anything compiles.
    pub fn missing(
        &self,
        root: &std::path::Path,
    ) -> Result<Option<&std::path::Path>, crate::error::FsError> {
        for dir in &self.paths {
            if !crate::fs::is_dir(root.join(dir))? {
                return Ok(Some(dir));
            }
        }
        Ok(None)
    }
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            system: true,
        }
    }
}
