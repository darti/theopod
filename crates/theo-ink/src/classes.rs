//! The 65 model classes and the three input modes.
//!
//! Mirrors `tools/ink-train/ink_train/classes.py`; tests check both
//! against the exported sidecar.

/// Raster side in pixels.
pub const RASTER: usize = 28;

/// A rasterised character: row-major, 0 background, 255 ink.
pub type Raster = [u8; RASTER * RASTER];

/// Number of model outputs.
pub const CLASS_COUNT: usize = 65;

/// One score per class, in [`Class::ALL`] order.
pub type Scores = [f32; CLASS_COUNT];

macro_rules! classes {
    ($($variant:ident = $name:literal),* $(,)?) => {
        /// A model output: a letter, a digit, a symbol or a merged class.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[expect(missing_docs, reason = "each variant is named after its character")]
        pub enum Class { $($variant),* }

        impl Class {
            /// Every class, in model output order.
            pub const ALL: [Class; CLASS_COUNT] = [$(Class::$variant),*];
        }

        /// Sidecar names, in model output order.
        static NAMES: [&str; CLASS_COUNT] = [$($name),*];
    };
}

classes! {
    A = "a", B = "b", C = "c", D = "d", E = "e", F = "f", G = "g", H = "h", I = "i",
    J = "j", K = "k", L = "l", M = "m", N = "n", O = "o", P = "p", Q = "q", R = "r",
    S = "s", T = "t", U = "u", V = "v", W = "w", X = "x", Y = "y", Z = "z",
    D0 = "0", D1 = "1", D2 = "2", D3 = "3", D4 = "4",
    D5 = "5", D6 = "6", D7 = "7", D8 = "8", D9 = "9",
    At = "@", Hash = "#", Amp = "&", Plus = "+", Equals = "=", Star = "*",
    Semicolon = ";", Colon = ":", Bang = "!", Question = "?", Quote = "\"",
    LParen = "(", RParen = ")", LBracket = "[", RBracket = "]", LBrace = "{",
    RBrace = "}", Less = "<", Greater = ">", Slash = "/", Dollar = "$",
    Percent = "%", Caret = "^", Tilde = "~", Bar = "|", Backslash = "\\",
    Dot = "dot", Tick = "tick", Dash = "dash",
}

impl Class {
    /// Returns the class at model output `index`, if any.
    pub fn from_index(index: usize) -> Option<Class> {
        Class::ALL.get(index).copied()
    }

    /// Returns this class's model output index.
    pub fn index(self) -> usize {
        self as usize
    }

    /// Returns the sidecar name (`"a"`, `"@"`, `"dot"`, …).
    pub fn name(self) -> &'static str {
        NAMES.get(self.index()).copied().unwrap_or("")
    }

    /// Returns the characters this class can type, most likely first.
    pub fn members(self) -> &'static [&'static str] {
        match self {
            Class::Dot => &["."],
            Class::Tick => &["'", "`", ","],
            Class::Dash => &["-", "_"],
            other => NAMES
                .get(other.index())
                .map(core::slice::from_ref)
                .unwrap_or(&[]),
        }
    }
}

/// The input mode: which classes the writer can type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The 26 letters (`abc`).
    Letters,
    /// The 10 digits (`123`).
    Digits,
    /// The 26 symbols and the dot, tick and dash classes (`#+=`).
    Symbols,
}

impl Mode {
    /// Returns the classes allowed in this mode.
    pub fn classes(self) -> &'static [Class] {
        let (start, end) = match self {
            Mode::Letters => (0, 26),
            Mode::Digits => (26, 36),
            Mode::Symbols => (36, CLASS_COUNT),
        };
        Class::ALL.get(start..end).unwrap_or(&[])
    }

    /// Returns the Slint `ink-mode` value (0, 1, 2).
    pub fn to_raw(self) -> i32 {
        match self {
            Mode::Letters => 0,
            Mode::Digits => 1,
            Mode::Symbols => 2,
        }
    }

    /// Returns the mode whose classes type `character`, if any.
    pub fn of(character: &str) -> Option<Mode> {
        [Mode::Letters, Mode::Digits, Mode::Symbols]
            .into_iter()
            .find(|mode| {
                mode.classes()
                    .iter()
                    .any(|c| c.members().contains(&character))
            })
    }

    /// Returns the mode for a Slint `ink-mode` value.
    pub fn from_raw(raw: i32) -> Option<Mode> {
        match raw {
            0 => Some(Mode::Letters),
            1 => Some(Mode::Digits),
            2 => Some(Mode::Symbols),
            _ => None,
        }
    }
}
