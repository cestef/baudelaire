//! Errors from reading the build's clock out of the environment.

use miette::Diagnostic;
use thiserror::Error;

use crate::ui::Code;
use crate::world::Clock;

#[derive(Debug, Error, Diagnostic)]
pub enum ClockError {
    #[error("{} is not a Unix timestamp: {}", Code(Clock::EPOCH), Code(.value))]
    #[diagnostic(
        code(baudelaire::clock::epoch),
        help("set it to whole seconds since 1970, or unset it to use today's date")
    )]
    Epoch {
        value: String,
        #[source]
        source: std::num::ParseIntError,
    },

    #[error("{} is outside the dates a build can carry: {}", Code(Clock::EPOCH), Code(.value))]
    #[diagnostic(code(baudelaire::clock::range))]
    Range {
        value: String,
        #[source]
        source: time::error::ComponentRange,
    },

    #[error("{} is not valid UTF-8: {}", Code(Clock::EPOCH), Code(.value))]
    #[diagnostic(code(baudelaire::clock::unicode))]
    Unicode { value: String },
}

impl ClockError {
    pub fn epoch(value: &str, source: std::num::ParseIntError) -> Self {
        Self::Epoch {
            value: value.to_owned(),
            source,
        }
    }

    pub fn range(value: &str, source: time::error::ComponentRange) -> Self {
        Self::Range {
            value: value.to_owned(),
            source,
        }
    }

    pub fn unicode(value: &std::ffi::OsStr) -> Self {
        Self::Unicode {
            value: value.to_string_lossy().into_owned(),
        }
    }
}
