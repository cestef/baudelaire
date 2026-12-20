//! Path-aware filesystem errors: [`FsError`] carries the operation and path an
//! `io::Error` does not, with a hint keyed off the OS error kind. Produced by
//! the [`crate::fs`] facade.

use std::fmt;
use std::io;
use std::path::PathBuf;

use miette::Diagnostic;
use thiserror::Error;

use crate::ui::markup;

/// A filesystem operation, named for error messages and for the diagnostic
/// code.
#[derive(Debug, Clone, Copy)]
pub enum Op {
    Read,
    Write,
    CreateDir,
    ReadDir,
    Copy,
    Rename,
    Remove,
    Canonicalize,
    Enter,
    Escape,
    Inspect,
}

impl Op {
    /// The verb a message reads with and the suffix its diagnostic code
    /// carries, in one arm each: rewording a message must never rename the code
    /// a user filters on.
    const fn spellings(self) -> (&'static str, &'static str) {
        match self {
            Self::Read => ("read", "read"),
            Self::Write => ("write", "write"),
            Self::CreateDir => ("create directory", "create_directory"),
            Self::ReadDir => ("read directory", "read_directory"),
            Self::Copy => ("copy", "copy"),
            Self::Rename => ("rename", "rename"),
            Self::Remove => ("remove", "remove"),
            Self::Canonicalize => ("resolve", "resolve"),
            Self::Enter => ("enter directory", "enter_directory"),
            Self::Escape => ("resolve inside its directory", "escape"),
            Self::Inspect => ("inspect", "inspect"),
        }
    }

    const fn code(self) -> &'static str {
        self.spellings().1
    }
}

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.spellings().0)
    }
}

/// A filesystem operation that failed on a specific path (or, for a two-path
/// operation like rename, from one path to another).
#[derive(Error, Debug)]
#[error("{}", self.summary())]
pub struct FsError {
    op: Op,
    path: PathBuf,
    /// The destination of a two-path operation (rename); `None` otherwise.
    dest: Option<PathBuf>,
    #[source]
    source: io::Error,
}

impl FsError {
    pub fn new(op: Op, path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self {
            op,
            path: path.into(),
            dest: None,
            source,
        }
    }

    /// A two-path failure, naming both the source and the destination.
    pub fn between(
        op: Op,
        from: impl Into<PathBuf>,
        to: impl Into<PathBuf>,
        source: io::Error,
    ) -> Self {
        Self {
            op,
            path: from.into(),
            dest: Some(to.into()),
            source,
        }
    }

    /// An error from a [`Root`](crate::fs::Root) operation, reported as
    /// [`Op::Escape`] when the path left the root.
    pub fn rooted(op: Op, path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::new(Self::observed(op, &source), path, source)
    }

    /// [`rooted`](Self::rooted) for a two-path operation.
    pub fn rooted_between(
        op: Op,
        from: impl Into<PathBuf>,
        to: impl Into<PathBuf>,
        source: io::Error,
    ) -> Self {
        Self::between(Self::observed(op, &source), from, to, source)
    }

    /// `op`, or [`Op::Escape`] for the error cap-std builds with `io::Error::new`
    /// when a path leaves its root: a real `EACCES` always carries an errno, so
    /// a `PermissionDenied` without one cannot be anything else.
    fn observed(op: Op, source: &io::Error) -> Op {
        let escaped =
            source.kind() == io::ErrorKind::PermissionDenied && source.raw_os_error().is_none();
        if escaped { Op::Escape } else { op }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// The OS error underneath, for a caller that maps it into another error
    /// type by its kind.
    pub fn into_source(self) -> io::Error {
        self.source
    }

    pub const fn escaped(&self) -> bool {
        matches!(self.op, Op::Escape)
    }

    fn summary(&self) -> String {
        match self.op {
            Op::Escape => markup!("`{}` leads outside its directory", self.path.display()),
            op => format!("failed to {op} {}", self.location()),
        }
    }

    /// The path portion of the message, built through [`markup!`] so a path
    /// carrying a delimiter of its own cannot open a span.
    fn location(&self) -> String {
        self.dest.as_ref().map_or_else(
            || markup!("`{}`", self.path.display()),
            |to| markup!("`{}` → `{}`", self.path.display(), to.display()),
        )
    }

    pub fn kind(&self) -> io::ErrorKind {
        self.source.kind()
    }

    /// Whether the failure means the path is simply not there: nothing at it,
    /// or a file where a directory on the way was expected.
    pub fn absent(&self) -> bool {
        matches!(
            self.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        )
    }
}

impl Diagnostic for FsError {
    fn code(&self) -> Option<Box<dyn fmt::Display + '_>> {
        Some(Box::new(format!("baudelaire::fs::{}", self.op.code())))
    }

    fn help(&self) -> Option<Box<dyn fmt::Display + '_>> {
        if self.escaped() {
            return Some(Box::new(
                "a symlink or `..` in the path leaves the directory it must stay inside: remove it",
            ));
        }
        let hint = match self.source.kind() {
            io::ErrorKind::NotFound => {
                "the path does not exist: check the spelling and that it was created"
            }
            io::ErrorKind::PermissionDenied => {
                "permission denied: check the file's ownership and mode"
            }
            io::ErrorKind::AlreadyExists => "the path already exists: remove it or pick another",
            _ => return None,
        };
        Some(Box::new(hint))
    }
}

/// A source read again only to point into it, which could not be read: the
/// diagnostic it decorates stands without its snippet, and says why. Shared, as
/// every finding in one file carries the same failure.
#[derive(Debug, Clone, Error, Diagnostic)]
#[error("could not read the source again to show where")]
#[diagnostic(code(baudelaire::snippet::unread), severity(advice))]
pub struct Unread {
    #[source]
    source: std::sync::Arc<crate::error::BaudelaireErrorKind>,
}

impl Unread {
    pub fn new(source: impl Into<crate::error::BaudelaireErrorKind>) -> Self {
        Self {
            source: std::sync::Arc::new(source.into()),
        }
    }
}
