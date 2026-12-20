//! Filesystem facade over `std::fs` that attaches path and operation context to
//! every error (see [`crate::error::FsError`]).
//!
//! The one place `std::fs` is named: the crate denies its methods and types
//! (`clippy.toml`), and the `#![expect]` in `ops` and `resolve`, the two
//! modules that call it, is the negative control, since an expectation the lint
//! no longer fulfils fails the build.

mod beneath;
mod contained;
mod ops;
mod resolve;
mod root;
mod walk;

pub use beneath::Beneath;
pub use contained::Contained;
#[cfg(all(test, unix))]
pub use ops::symlink;
pub use ops::{
    copy, create_dir_all, exists, is_dir, is_file, is_symlink, open, present, read, read_dir,
    read_to_string, remove_dir_all, remove_file, rename, write, write_all, write_atomic,
};
pub use resolve::{canonical, canonicalize, expanded, plain, resolved, under_home};
pub use root::Root;
pub use walk::{Tree, Walk};
