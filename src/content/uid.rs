//! A page's identity: a random TID-shaped key, written once into its frontmatter.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

use crate::atproto::id::{ALPHABET, Rkey};
use crate::ui::Code;

/// A page's stable identity, which survives a rename because it lives in the file.
///
/// It is 63 random bits spelled as an atproto TID, so it is also a valid record
/// key. Parsing is strict, so one value has exactly one spelling: the first
/// character carries the top three bits, and the 64th is always clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Uid(u64);

/// Why a value is not a [`Uid`].
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum Malformed {
    #[error("it has {got} characters, and an id has {}", Uid::LEN)]
    Length { got: usize },
    #[error("{} is not one of the characters an id is spelled with", Code(.found))]
    Alphabet { found: char },
    #[error("an id starts with one of `234567ab`, and this starts with {}", Code(.found))]
    Top { found: char },
    #[error("it is {}, and an id is a string", Code(.got))]
    Kind { got: String },
}

impl Uid {
    /// The characters in a spelled id.
    pub const LEN: usize = 13;

    /// The first digit no id reaches: 13 digits of 5 bits carry 65, an id has 63,
    /// so the first digit keeps only its low 3.
    const TOP: u64 = 1 << (5 - (Self::LEN as u64 * 5 - 63));

    /// A fresh random id.
    pub fn generate() -> Result<Self, getrandom::Error> {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes)?;
        Ok(Self(u64::from_be_bytes(bytes) & 0x7fff_ffff_ffff_ffff))
    }
}

impl fmt::Display for Uid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(Rkey::tid(self.0).as_str())
    }
}

impl FromStr for Uid {
    type Err = Malformed;

    fn from_str(text: &str) -> Result<Self, Malformed> {
        let got = text.chars().count();
        if got != Self::LEN {
            return Err(Malformed::Length { got });
        }
        let mut bits = 0u64;
        for (index, found) in text.chars().enumerate() {
            let digit = ALPHABET
                .iter()
                .zip(0u64..)
                .find_map(|(byte, digit)| (char::from(*byte) == found).then_some(digit))
                .ok_or(Malformed::Alphabet { found })?;
            if index == 0 && digit >= Self::TOP {
                return Err(Malformed::Top { found });
            }
            bits = bits << 5 | digit;
        }
        Ok(Self(bits))
    }
}

impl Serialize for Uid {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Uid {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::{Malformed, Uid};

    #[test]
    fn a_spelling_parses_back_to_the_value_that_wrote_it() {
        let uid = Uid::generate().expect("the system has entropy");
        assert_eq!(uid.to_string().parse::<Uid>(), Ok(uid));
        let json = serde_json::to_string(&uid).expect("serializes");
        assert_eq!(json, format!("\"{uid}\""));
        assert_eq!(serde_json::from_str::<Uid>(&json).expect("reads"), uid);
    }

    #[test]
    fn a_generated_id_matches_the_record_key_shape() {
        let shape = regex::Regex::new("^[234567abcdefghij][234567abcdefghijklmnopqrstuvwxyz]{12}$")
            .expect("a valid pattern");
        for _ in 0..256 {
            let uid = Uid::generate().expect("the system has entropy");
            assert!(shape.is_match(&uid.to_string()), "{uid}");
        }
    }

    #[test]
    fn a_spelling_that_is_not_an_id_is_refused_for_its_own_reason() {
        assert_eq!(
            "3lbm7wqk2fh6".parse::<Uid>(),
            Err(Malformed::Length { got: 12 })
        );
        assert_eq!(
            "3lbm7wqk2fh6x1".parse::<Uid>(),
            Err(Malformed::Length { got: 14 })
        );
        assert_eq!(
            "3lbm7wqk2fh61".parse::<Uid>(),
            Err(Malformed::Alphabet { found: '1' })
        );
        assert_eq!(
            "3LBM7WQK2FH6X".parse::<Uid>(),
            Err(Malformed::Alphabet { found: 'L' })
        );
        assert_eq!(
            "z3lbm7wqk2fh6".parse::<Uid>(),
            Err(Malformed::Top { found: 'z' })
        );
    }

    #[test]
    fn the_largest_and_smallest_ids_are_accepted() {
        assert!("2222222222222".parse::<Uid>().is_ok());
        assert!("bzzzzzzzzzzzz".parse::<Uid>().is_ok());
        assert_eq!(
            "czzzzzzzzzzzz".parse::<Uid>(),
            Err(Malformed::Top { found: 'c' })
        );
        assert_eq!(
            "jzzzzzzzzzzzz".parse::<Uid>(),
            Err(Malformed::Top { found: 'j' })
        );
    }

    #[test]
    fn every_accepted_spelling_prints_back_as_itself() {
        for top in "234567abcdefghijklmnopqrstuvwxyz".chars() {
            for tail in ["2222222222222", "zzzzzzzzzzzzz", "3lbm7wqk2fh6x"] {
                let spelled: String = std::iter::once(top).chain(tail.chars().skip(1)).collect();
                if let Ok(uid) = spelled.parse::<Uid>() {
                    assert_eq!(uid.to_string(), spelled);
                }
            }
        }
    }
}
