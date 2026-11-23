//! Splits source text into tokens.

use crate::Error;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    Int(u64),
    Ident(String),
    /// A string literal's bytes, escapes resolved.
    Str(Vec<u8>),
    /// Operators and punctuation, spelled as in the source: "<-", "<s", "{", ...
    Op(&'static str),
}

/// A token and the byte offset where it starts.
pub type Spanned = (Tok, usize);

/// Every operator, longest spelling first so that "<=s" wins over "<".
const OPS: &[&str] = &[
    "<=s", "<=u", ">=s", ">=u", ">>s", ">>u", "<-", "<<", "<s", "<u", ">s", ">u", "==", "!=", "+", "-", "&", "|", "^",
    "~", "=", "?", ":", ";", ",", "*", "(", ")", "[", "]", "{", "}",
];

pub fn lex(src: &str) -> Result<Vec<Spanned>, Error> {
    let mut toks = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let rest = &src[i..];
        let c = rest.chars().next().unwrap();
        if c.is_whitespace() {
            i += c.len_utf8();
        } else if rest.starts_with("//") {
            i += rest.find('\n').unwrap_or(rest.len());
        } else if c == '"' {
            let (bytes, len) = string_literal(rest).ok_or_else(|| Error::at(i, "malformed string literal"))?;
            toks.push((Tok::Str(bytes), i));
            i += len;
        } else if c == '\'' {
            let (value, len) = char_literal(rest).ok_or_else(|| Error::at(i, "malformed character literal"))?;
            toks.push((Tok::Int(value), i));
            i += len;
        } else if c.is_ascii_digit() {
            let len = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
            toks.push((Tok::Int(int(&rest[..len]).ok_or_else(|| Error::at(i, "malformed number"))?), i));
            i += len;
        } else if c.is_ascii_alphabetic() || c == '_' {
            let len = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
            toks.push((Tok::Ident(rest[..len].to_string()), i));
            i += len;
        } else if let Some(op) = OPS.iter().find(|op| rest.starts_with(**op)) {
            toks.push((Tok::Op(op), i));
            i += op.len();
        } else {
            let msg = match c {
                '<' | '>' => format!("'{c}' needs a signedness: use '{c}s' or '{c}u'"),
                _ => format!("unexpected character {c:?}"),
            };
            return Err(Error::at(i, msg));
        }
    }
    Ok(toks)
}

/// The byte an escape stands for: `\n \t \r \0 \\ \' \"`.
fn escape(c: u8) -> Option<u8> {
    Some(match c {
        b'n' => b'\n',
        b't' => b'\t',
        b'r' => b'\r',
        b'0' => 0,
        b'\\' | b'\'' | b'"' => c,
        _ => return None,
    })
}

/// A character literal at the start of `text`, such as `'a'` or `'\n'`:
/// its byte value and its length.
fn char_literal(text: &str) -> Option<(u64, usize)> {
    let b = text.as_bytes();
    let (value, len) = match *b.get(1)? {
        b'\\' => (escape(*b.get(2)?)?, 4),
        b'\'' => return None,
        c if c.is_ascii() && !c.is_ascii_control() => (c, 3),
        _ => return None,
    };
    (b.get(len - 1) == Some(&b'\'')).then_some((value as u64, len))
}

/// A string literal at the start of `text`, such as `"hi\n"`: its bytes
/// and its length. Printable ASCII and escapes only.
fn string_literal(text: &str) -> Option<(Vec<u8>, usize)> {
    let b = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 1);
    loop {
        match *b.get(i)? {
            b'"' => return Some((out, i + 1)),
            b'\\' => {
                out.push(escape(*b.get(i + 1)?)?);
                i += 2;
            }
            c if c.is_ascii() && !c.is_ascii_control() => {
                out.push(c);
                i += 1;
            }
            _ => return None,
        }
    }
}

/// Decimal, 0x hex, or 0b binary, with optional `_` separators.
fn int(text: &str) -> Option<u64> {
    let text = text.replace('_', "");
    let (digits, radix) = match text.get(..2) {
        Some("0x") => (&text[2..], 16),
        Some("0b") => (&text[2..], 2),
        _ => (&text[..], 10),
    };
    u64::from_str_radix(digits, radix).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(src).unwrap().into_iter().map(|(t, _)| t).collect()
    }

    fn id(s: &str) -> Tok {
        Tok::Ident(s.into())
    }

    #[test]
    fn assignment() {
        assert_eq!(toks("rd <- rs1 + 0x1F"), [id("rd"), Tok::Op("<-"), id("rs1"), Tok::Op("+"), Tok::Int(31)]);
    }

    #[test]
    fn signed_operators_are_single_tokens() {
        assert_eq!(toks("a <s b"), [id("a"), Tok::Op("<s"), id("b")]);
        assert_eq!(toks("a >>u 2"), [id("a"), Tok::Op(">>u"), Tok::Int(2)]);
        assert_eq!(toks("a<=s b"), [id("a"), Tok::Op("<=s"), id("b")]);
        assert_eq!(toks("a << b"), [id("a"), Tok::Op("<<"), id("b")]);
    }

    #[test]
    fn numbers() {
        assert_eq!(toks("10 0x_ff 0b101 1_000"), [Tok::Int(10), Tok::Int(255), Tok::Int(5), Tok::Int(1000)]);
    }

    #[test]
    fn positions_are_byte_offsets() {
        let pos: Vec<usize> = lex("if a { b }").unwrap().into_iter().map(|(_, p)| p).collect();
        assert_eq!(pos, [0, 3, 5, 7, 9]);
    }

    #[test]
    fn bare_comparison_needs_a_signedness() {
        let e = lex("a < b").unwrap_err();
        assert_eq!((e.pos, e.msg.as_str()), (2, "'<' needs a signedness: use '<s' or '<u'"));
        assert!(lex("a >> b").unwrap_err().msg.contains("'>s' or '>u'"));
    }

    #[test]
    fn comments_and_characters() {
        assert_eq!(toks("a, *b // c\nd"), [id("a"), Tok::Op(","), Tok::Op("*"), id("b"), id("d")]);
        assert_eq!(toks(r"'a' '\n' '\\' '\'' '\0'"), [97, 10, 92, 39, 0].map(Tok::Int));
        for bad in ["'ab'", "''", r"'\q'", "'a", "'é'"] {
            assert_eq!(lex(bad).unwrap_err().msg, "malformed character literal", "{bad}");
        }
        assert_eq!(
            toks(r#"f("a\"b\n", "")"#)[2..5],
            [Tok::Str(b"a\"b\n".to_vec()), Tok::Op(","), Tok::Str(Vec::new())]
        );
        for bad in [r#""abc"#, r#""\q""#, "\"é\""] {
            assert_eq!(lex(bad).unwrap_err().msg, "malformed string literal", "{bad}");
        }
    }

    #[test]
    fn bad_input() {
        assert_eq!(lex("a @ b").unwrap_err().msg, "unexpected character '@'");
        assert_eq!(lex("0xZZ").unwrap_err().msg, "malformed number");
        assert_eq!(lex("99999999999999999999").unwrap_err().msg, "malformed number");
    }
}
