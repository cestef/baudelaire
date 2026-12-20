use std::io;
#[cfg(any(feature = "js", feature = "sass"))]
use std::path::PathBuf;
use std::sync::Arc;

use crate::error::Result;
use crate::fs::Root;

/// One of a theme's directories, opened through the theme's root each time it
/// is read.
#[derive(Debug, Clone)]
pub struct Part {
    root: Arc<Root>,
    name: &'static str,
}

impl Part {
    pub(crate) fn new(root: Arc<Root>, name: &'static str) -> Self {
        Self { root, name }
    }

    /// Where the directory is, for a search path, never to open.
    #[cfg(any(feature = "js", feature = "sass"))]
    pub fn path(&self) -> PathBuf {
        self.root.display(self.name)
    }

    /// The directory as a root of its own, or `None` when the theme ships none
    /// or it is a link leading out of the theme: a package unpacks its
    /// symlinks as written, so its `static/` could otherwise publish any
    /// directory of the machine.
    pub fn open(&self) -> Result<Option<Root>> {
        match self.root.open_dir(self.name) {
            Ok(dir) => Ok(Some(dir)),
            Err(error) if error.escaped() || error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}
