//! The process environment, where a variable that is set but not unicode is an
//! error rather than unset.

use crate::error::EnvError;

/// One environment variable, named.
#[derive(Debug, Clone, Copy)]
pub struct Var<'a>(pub &'a str);

impl Var<'_> {
    /// Its value, or `None` when it is not set; an empty value is set.
    pub fn get(self) -> Result<Option<String>, EnvError> {
        match std::env::var(self.0) {
            Ok(value) => Ok(Some(value)),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(std::env::VarError::NotUnicode(value)) => Err(EnvError::unicode(self.0, &value)),
        }
    }

    /// Its value when set and not empty, the reading most variables are given.
    pub fn filled(self) -> Result<Option<String>, EnvError> {
        Ok(self.get()?.filter(|value| !value.is_empty()))
    }
}
