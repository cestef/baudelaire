//! A step that failed, followed by an undo that failed as well: both are kept.

use std::fmt;

use miette::Diagnostic;
use thiserror::Error;

use super::BaudelaireErrorKind;

/// The step whose undo failed, named for the message.
#[derive(Debug, Clone, Copy)]
pub enum Step {
    Build,
    PublishAssets,
    UploadFile,
    WriteFile,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Build => "building the site",
            Self::PublishAssets => "publishing the assets",
            Self::UploadFile => "uploading a file",
            Self::WriteFile => "writing a file",
        })
    }
}

/// `cause` is what failed first; `undo` is what went wrong restoring the state before it.
#[derive(Debug, Error, Diagnostic)]
#[error("{step} failed, and so did restoring what was there before")]
#[diagnostic(
    code(baudelaire::rollback),
    help("the first error is the cause; check the destination by hand before building again")
)]
pub struct Unrestored {
    pub step: Step,
    #[source]
    pub cause: Box<BaudelaireErrorKind>,
    #[related]
    pub undo: Vec<BaudelaireErrorKind>,
}

impl Unrestored {
    pub fn new(
        step: Step,
        cause: impl Into<BaudelaireErrorKind>,
        undo: impl Into<BaudelaireErrorKind>,
    ) -> Self {
        Self {
            step,
            cause: Box::new(cause.into()),
            undo: vec![undo.into()],
        }
    }
}

#[cfg(test)]
mod tests {
    use miette::Diagnostic;

    use super::{Step, Unrestored};
    use crate::error::{FsError, Op};

    #[test]
    fn the_first_failure_is_the_cause_and_the_undo_is_related() {
        let io = |kind| std::io::Error::from(kind);
        let error = Unrestored::new(
            Step::PublishAssets,
            FsError::new(
                Op::Rename,
                "staged",
                io(std::io::ErrorKind::PermissionDenied),
            ),
            FsError::new(Op::Rename, "aside", io(std::io::ErrorKind::NotFound)),
        );

        assert!(std::error::Error::source(&error).is_some());
        assert!(matches!(
            &*error.cause,
            crate::error::BaudelaireErrorKind::Fs(fs)
                if fs.kind() == std::io::ErrorKind::PermissionDenied
        ));
        let undo: Vec<_> = error.related().expect("related").collect();
        assert_eq!(undo.len(), 1);
        assert!(undo[0].to_string().contains("aside"), "{}", undo[0]);
    }
}
