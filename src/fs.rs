//! Filesystem facade over `std::fs` that attaches path and operation context to
//! every error (see [`crate::error::FsError`]).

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
