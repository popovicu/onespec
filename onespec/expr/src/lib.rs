//! What OneSpec's languages (instruction semantics, OSA) share: tokens,
//! operators and their precedence, and a parser that climbs that
//! precedence. Each language plugs in its own operands and builds its own
//! syntax tree. `no_std`, so it runs anywhere, the browser included.

#![no_std]

extern crate alloc;

pub mod lex;
pub mod ops;
pub mod parse;

use alloc::format;
use alloc::string::String;

/// A problem at a byte offset in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub pos: usize,
    pub msg: String,
}

impl Error {
    pub fn at(pos: usize, msg: impl Into<String>) -> Error {
        Error { pos, msg: msg.into() }
    }

    /// The message, followed by the source line with a caret under `pos`.
    pub fn render(&self, src: &str) -> String {
        format!("{}\n    {src}\n    {}^", self.msg, " ".repeat(self.pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_points_at_the_offset() {
        let e = Error::at(3, "oops");
        assert_eq!(e.render("a < b"), "oops\n    a < b\n       ^");
    }
}
