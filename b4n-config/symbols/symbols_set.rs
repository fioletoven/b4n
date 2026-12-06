use serde::{Deserialize, Serialize};
use std::borrow::Cow;

use crate::define_symbols_set;

define_symbols_set! {
    left_sep:  '', '', '▒';
    right_sep: '', '', '▒';
    left_end: '', '', '░';
    right_end: '', '', '░';
    error: '', '⨯', '⨯';
    back: '󰕍', '←', '←';
    accept: '', '⏎', '→';
    hint: '', '☼', '☼';
    prompt: '', '❭', '›';
    separator: '', '❭', '›';
    scrollbar: '┃', '┃', '┃';
    content: '', '≡', '≡';
    filter: '', '▽', '▼';
    pin: '󰐃', '▼', '●';
    pod: '', '▤';
    container: '', '▢';
    modified: '', '*', '*';
    impersonate: '󰗹', '☺', '☺';
    dir: '', '⬓', '▫';
    dir_rev: '', '⬓', '▪';
    select: '', '⬒', '▴';
    user: '', '☻', '☻';
    action: '';
    plugin: '';
    extension: '';
    input: '';
    structure: '', '≈', '≈';
    bound: '', '≡', '≡';
    unbound: '', '≠', '≠';
    link: '󰌷', '☍', '☍';
    lock: '', '', '⊘';
    mouse: '󰍽', '⬉', '⬉';
    theme: '', 'ᵀ', 'ᵀ';
    download: '󰶡', '↓', '↓';
    upload: '󰶣', '↑', '↑';
    search: '', '⌕', '⌕';
    all: '', '≡', '≡';
    edit: '', '±', '±';
    view: '', '◉', ' ';
    decoded: '', '⨯', 'x';
    checked: '󰄵', '■', '■';
    unchecked: '', '□', '□';
    opened: '', '▾', '▾';
    closed: '', '▸', '▸';
}

/// A single symbol representation.
#[derive(Debug, Clone)]
pub struct Symbol {
    pub ch: char,
    pub raw: &'static str,
    pub right: &'static str,
}

impl std::ops::Deref for Symbol {
    type Target = str;
    fn deref(&self) -> &str {
        self.raw
    }
}

impl From<&Symbol> for Cow<'_, str> {
    fn from(value: &Symbol) -> Self {
        value.raw.into()
    }
}

/// Available symbol sets.
#[derive(Default, Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Symbols {
    #[default]
    NerdFont,
    Powerline,
    Plain,
}

impl Symbols {
    /// Returns all available symbol sets.
    pub const ALL: [Self; 3] = [Self::NerdFont, Self::Powerline, Self::Plain];

    /// Returns the string representation of the symbol set.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NerdFont => "nerdfont",
            Self::Powerline => "powerline",
            Self::Plain => "plain",
        }
    }
}

impl std::ops::Deref for Symbols {
    type Target = SymbolsSet;

    fn deref(&self) -> &'static SymbolsSet {
        match self {
            Symbols::NerdFont => &Symbols::NF,
            Symbols::Powerline => &Symbols::PL,
            Symbols::Plain => &Symbols::PLAIN,
        }
    }
}

impl From<usize> for Symbols {
    fn from(value: usize) -> Self {
        match value {
            1 => Symbols::Powerline,
            2 => Symbols::NerdFont,
            _ => Symbols::Plain,
        }
    }
}
