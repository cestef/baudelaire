//! Filesystem facade over `std::fs` that attaches path and operation context to
//! every error (see [`crate::error::FsError`]).
//!
//! The one place `std::fs` is named: the crate denies its methods and types
//! (`clippy.toml`), and the `#[expect]` below is the negative control, since an
//! expectation the lint no longer fulfils fails the build.

#![expect(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the facade is the one module that calls `std::fs`"
)]

mod beneath;
mod contained;
mod ops;
mod resolve;
mod root;
mod walk;

pub use beneath::Beneath;
pub use contained::Contained;
pub use ops::{
    copy, create_dir_all, exists, is_dir, is_file, open, present, read, read_dir, read_to_string,
    remove_dir_all, remove_file, rename, write, write_all, write_atomic,
};
pub use resolve::{canonical, canonicalize, expanded, plain, resolved, under_home};
pub use root::Root;
pub use walk::{Tree, Walk};
