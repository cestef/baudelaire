//! What a build calls today: the instant `SOURCE_DATE_EPOCH` fixes, or the
//! wall clock.

use std::env::VarError;

use time::OffsetDateTime;

use crate::error::ClockError;

/// The instant a build's displayed date comes from.
///
/// Scheduling never reads it: Nix exports a 1980 epoch to every build, and a
/// post is published or not by the real present (`Page::withheld`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    Wall,
    Fixed(OffsetDateTime),
}

impl Clock {
    /// The reproducible-builds variable typst-cli also reads.
    pub(crate) const EPOCH: &str = "SOURCE_DATE_EPOCH";

    /// The clock the environment asks for: fixed when `SOURCE_DATE_EPOCH` is
    /// set and not empty, the wall clock otherwise.
    pub fn system() -> Result<Self, ClockError> {
        match std::env::var(Self::EPOCH) {
            Err(VarError::NotPresent) => Ok(Self::Wall),
            Ok(value) if value.is_empty() => Ok(Self::Wall),
            Ok(value) => value.parse(),
            Err(VarError::NotUnicode(value)) => Err(ClockError::unicode(&value)),
        }
    }

    pub fn now(self) -> OffsetDateTime {
        match self {
            Self::Wall => OffsetDateTime::now_utc(),
            Self::Fixed(at) => at,
        }
    }
}

/// A `SOURCE_DATE_EPOCH` value: whole seconds since 1970, as typst-cli parses it.
impl std::str::FromStr for Clock {
    type Err = ClockError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let seconds: i64 = value
            .parse()
            .map_err(|source| ClockError::epoch(value, source))?;
        OffsetDateTime::from_unix_timestamp(seconds)
            .map(Self::Fixed)
            .map_err(|source| ClockError::range(value, source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_epoch_fixes_the_instant() {
        let clock: Clock = "315532800".parse().expect("epoch");
        assert_eq!(clock.now().date().to_string(), "1980-01-01");
        assert_eq!(clock.now(), clock.now());
    }

    #[test]
    fn a_value_that_is_not_whole_seconds_is_refused() {
        for value in ["1.5", "soon", " 315532800", "2026-01-01"] {
            assert!(matches!(
                value.parse::<Clock>(),
                Err(ClockError::Epoch { .. })
            ));
        }
    }

    #[test]
    fn an_epoch_past_what_a_date_can_hold_is_refused() {
        assert!(matches!(
            i64::MAX.to_string().parse::<Clock>(),
            Err(ClockError::Range { .. })
        ));
    }
}
