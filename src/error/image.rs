//! Lifting an image out of the page DOM and into the asset tree.

use miette::Diagnostic;
use thiserror::Error;

use crate::ui::Code;

/// An image marker the render pass refused to resolve, fatal because the
/// element is already in the page and continuing would ship a `<src>` naming a
/// file the build declined to write.
#[derive(Debug, Error, Diagnostic)]
pub enum ImageError {
    #[error("{} is not a path inside the project", Code(.path))]
    #[diagnostic(
        code(baudelaire::image::escaping),
        help(
            "the image marker is written by baudelaire's own show rule, from a \
             path typst has already resolved inside the project, so it never \
             carries `..` or a root: this one was written by hand, and the file \
             it names is read and copied by the build rather than by typst"
        )
    )]
    Escaping { path: String },

    #[error("{} could not be located", Code(.path))]
    #[diagnostic(code(baudelaire::image::unresolved))]
    Unresolved {
        path: String,
        #[source]
        source: typst::diag::FileError,
    },

    #[error("{} could not be read", Code(.path))]
    #[diagnostic(code(baudelaire::image::unreadable))]
    Unreadable {
        path: String,
        #[source]
        source: crate::error::FsError,
    },
}

impl ImageError {
    pub fn escaping(path: &str) -> Self {
        Self::Escaping {
            path: path.to_owned(),
        }
    }

    pub fn unreadable(path: &str, source: crate::error::FsError) -> Self {
        Self::Unreadable {
            path: path.to_owned(),
            source,
        }
    }

    pub fn unresolved(path: &str, source: typst::diag::FileError) -> Self {
        Self::Unresolved {
            path: path.to_owned(),
            source,
        }
    }
}
