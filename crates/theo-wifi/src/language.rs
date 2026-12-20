//! The interface language of the pod.

/// An interface language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// French.
    Fr,
    /// English.
    En,
}

impl Language {
    /// The stable code stored in flash.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Fr => 0,
            Self::En => 1,
        }
    }

    /// The language of a stored code; `None` for an unknown one.
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Fr),
            1 => Some(Self::En),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "language_tests.rs"]
mod language_tests;
