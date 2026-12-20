//! Errors from reading the process environment.

use miette::Diagnostic;
use thiserror::Error;

use crate::ui::Code;

#[derive(Debug, Error, Diagnostic)]
pub enum EnvError {
    #[error("{} is set but not valid UTF-8: {}", Code(.name), Code(.value))]
    #[diagnostic(
        code(baudelaire::env::unicode),
        help("set it to valid UTF-8, or unset it")
    )]
    Unicode { name: String, value: String },
}

impl EnvError {
    pub fn unicode(name: &str, value: &std::ffi::OsStr) -> Self {
        Self::Unicode {
            name: name.to_owned(),
            value: value.to_string_lossy().into_owned(),
        }
    }
}
