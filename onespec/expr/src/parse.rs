//! A parser over tokens with the shared expression grammar built in.
//! Statement parsers (instruction semantics, OSA) drive it: they look at
//! tokens with `peek`, `eat`, and `keyword`, and call `expr` with their
//! `Grammar`, which parses operands and builds the language's own tree.
//!
//! The shared expression grammar, in EBNF:
//!
//! ```text
//! expr    = binary [ "?" expr ":" expr ] ;
//! binary  = unary { OP unary } ;                           (* OP: see below *)
//! unary   = "-" unary | "~" unary | "(" expr ")" | operand ;  (* operand: per language *)
//! ```
//!
//! Binary operators, loosest first; each level is left-associative except
//! comparisons, which do not chain:
//!
//! ```text
//! ==  !=  <s  <u  <=s  <=u  >s  >u  >=s  >=u
//! |
//! ^
//! &
//! <<  >>s  >>u
//! +  -
//! ```
//!
//! Tokens (see `lex`): `INT` is decimal, `0x` hex, or `0b` binary, with
//! optional `_` separators; a name is an identifier other than the
//! language's keywords.

use crate::Error;
use crate::lex::{Spanned, Tok, lex};
use crate::ops::{BINARY_OPS, BinOp, UnOp};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// What a language plugs into the shared expression grammar: its operands
/// (numbers, names, and whatever else it has), and how it builds its tree.
pub trait Grammar {
    type Expr;
    /// Parses an operand: whatever is not a unary operator or parentheses.
    fn operand(&self, p: &mut Parser) -> Result<Self::Expr, Error>;
    fn unary(&self, op: UnOp, x: Self::Expr) -> Self::Expr;
    fn binary(&self, op: BinOp, a: Self::Expr, b: Self::Expr) -> Self::Expr;
    /// `cond ? a : b`
    fn cond(&self, cond: Self::Expr, a: Self::Expr, b: Self::Expr) -> Self::Expr;
}

pub struct Parser {
    toks: Vec<Spanned>,
    i: usize,
    end: usize,
    keywords: &'static [&'static str],
}

impl Parser {
    /// A parser of `src`, whose language reserves `keywords`.
    pub fn new(src: &str, keywords: &'static [&'static str]) -> Result<Parser, Error> {
        Ok(Parser { toks: lex(src)?, i: 0, end: src.len(), keywords })
    }

    pub fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.i).map(|(t, _)| t)
    }

    /// The token after the next one.
    pub fn peek2(&self) -> Option<&Tok> {
        self.toks.get(self.i + 1).map(|(t, _)| t)
    }

    /// Where the next token starts, or the end of the source.
    pub fn pos(&self) -> usize {
        self.toks.get(self.i).map_or(self.end, |(_, p)| *p)
    }

    pub fn at_op(&self, op: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(o)) if *o == op)
    }

    /// Takes the operator `op` if it comes next.
    pub fn eat(&mut self, op: &str) -> bool {
        let hit = self.at_op(op);
        if hit {
            self.i += 1;
        }
        hit
    }

    pub fn expect(&mut self, op: &str) -> Result<(), Error> {
        if self.eat(op) { Ok(()) } else { Err(self.unexpected(&format!("'{op}'"))) }
    }

    /// Takes the next token, whatever it is.
    pub fn skip(&mut self) {
        self.i += 1;
    }

    /// Takes the keyword `k` if it comes next.
    pub fn keyword(&mut self, k: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Ident(s)) if s == k);
        if hit {
            self.i += 1;
        }
        hit
    }

    /// Fails unless every token was used.
    pub fn finish(&self, wanted: &str) -> Result<(), Error> {
        match self.peek() {
            None => Ok(()),
            Some(_) => Err(self.unexpected(wanted)),
        }
    }

    /// "expected `wanted`, found ..." at the next token.
    pub fn unexpected(&self, wanted: &str) -> Error {
        let found = match self.peek() {
            None => "end of input".to_string(),
            Some(Tok::Int(n)) => n.to_string(),
            Some(Tok::Ident(s)) => format!("'{s}'"),
            Some(Tok::Op(o)) => format!("'{o}'"),
            Some(Tok::Str(_)) => "a string".to_string(),
        };
        Error::at(self.pos(), format!("expected {wanted}, found {found}"))
    }

    /// Whether `s` is a name rather than a keyword.
    pub fn is_name(&self, s: &str) -> bool {
        !self.keywords.contains(&s)
    }

    /// A name that is not a keyword, and its position.
    pub fn ident(&mut self) -> Result<(String, usize), Error> {
        match self.peek() {
            Some(Tok::Ident(s)) if self.is_name(s) => {
                let out = (s.clone(), self.pos());
                self.i += 1;
                Ok(out)
            }
            _ => Err(self.unexpected("a name")),
        }
    }

    /// Takes a number, if one comes next.
    pub fn int(&mut self) -> Option<(u64, usize)> {
        match self.peek() {
            Some(Tok::Int(n)) => {
                let out = (*n, self.pos());
                self.i += 1;
                Some(out)
            }
            _ => None,
        }
    }

    /// `cond ? a : b`, or a binary expression.
    pub fn expr<G: Grammar>(&mut self, g: &G) -> Result<G::Expr, Error> {
        let cond = self.binary(g, 0)?;
        if !self.eat("?") {
            return Ok(cond);
        }
        let a = self.expr(g)?;
        self.expect(":")?;
        let b = self.expr(g)?;
        Ok(g.cond(cond, a, b))
    }

    fn binary_op(&self) -> Option<(BinOp, u8)> {
        match self.peek()? {
            Tok::Op(o) => BINARY_OPS.iter().find(|x| x.1 == *o).map(|x| (x.0, x.2)),
            _ => None,
        }
    }

    /// Operators binding tighter than `min`, left to right.
    fn binary<G: Grammar>(&mut self, g: &G, min: u8) -> Result<G::Expr, Error> {
        let mut lhs = self.unary(g)?;
        while let Some((op, prec)) = self.binary_op().filter(|&(_, p)| p > min) {
            self.i += 1;
            let rhs = self.binary(g, prec)?;
            lhs = g.binary(op, lhs, rhs);
            if prec == 1 && self.binary_op().is_some_and(|(_, p)| p == 1) {
                return Err(Error::at(self.pos(), "comparisons cannot be chained; add parentheses"));
            }
        }
        Ok(lhs)
    }

    /// `-x`, `~x`, `(expr)`, or an operand.
    pub fn unary<G: Grammar>(&mut self, g: &G) -> Result<G::Expr, Error> {
        for op in [UnOp::Neg, UnOp::Not] {
            if self.eat(op.spelling()) {
                let x = self.unary(g)?;
                return Ok(g.unary(op, x));
            }
        }
        if self.eat("(") {
            let e = self.expr(g)?;
            self.expect(")")?;
            return Ok(e);
        }
        g.operand(self)
    }
}

/// Parses a single expression, e.g. "rs1 + imm", in a language reserving
/// `keywords`.
pub fn parse_expr<G: Grammar>(src: &str, keywords: &'static [&'static str], g: &G) -> Result<G::Expr, Error> {
    let mut p = Parser::new(src, keywords)?;
    let e = p.expr(g)?;
    p.finish("end of input")?;
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grammar whose operands are numbers and names, building
    /// S-expressions such as `(+ a 1)`.
    struct Sexp;

    impl Grammar for Sexp {
        type Expr = String;
        fn operand(&self, p: &mut Parser) -> Result<String, Error> {
            if let Some((n, _)) = p.int() {
                return Ok(n.to_string());
            }
            p.ident().map(|(name, _)| name).map_err(|_| p.unexpected("an expression"))
        }
        fn unary(&self, op: UnOp, x: String) -> String {
            format!("({} {x})", op.spelling())
        }
        fn binary(&self, op: BinOp, a: String, b: String) -> String {
            format!("({} {a} {b})", op.spelling())
        }
        fn cond(&self, c: String, a: String, b: String) -> String {
            format!("(? {c} {a} {b})")
        }
    }

    /// Parses one expression and prints it back.
    fn e(src: &str) -> String {
        parse_expr(src, &["if"], &Sexp).unwrap()
    }

    fn err(src: &str) -> (usize, String) {
        let x = parse_expr(src, &["if"], &Sexp).unwrap_err();
        (x.pos, x.msg)
    }

    #[test]
    fn precedence() {
        assert_eq!(e("a + b << c & d | e ^ f"), "(| (& (<< (+ a b) c) d) (^ e f))");
        assert_eq!(e("a & 1 == 0"), "(== (& a 1) 0)");
        assert_eq!(e("a - b - c"), "(- (- a b) c)");
        assert_eq!(e("-a + ~b"), "(+ (- a) (~ b))");
        assert_eq!(e("(a + b) << 1"), "(<< (+ a b) 1)");
    }

    #[test]
    fn conditional_expression() {
        assert_eq!(e("(a <s b) ? 1 : 0"), "(? (<s a b) 1 0)");
        assert_eq!(e("a ? b : c ? d : e"), "(? a b (? c d e))");
    }

    #[test]
    fn errors() {
        assert_eq!(err("a +"), (3, "expected an expression, found end of input".into()));
        assert_eq!(err("a == b == c"), (7, "comparisons cannot be chained; add parentheses".into()));
        assert_eq!(err("(a"), (2, "expected ')', found end of input".into()));
        assert_eq!(err("a b"), (2, "expected end of input, found 'b'".into()));
        assert_eq!(err("a < b"), (2, "'<' needs a signedness: use '<s' or '<u'".into()));
    }

    #[test]
    fn keywords_are_not_names() {
        assert_eq!(err("if + 1"), (0, "expected an expression, found 'if'".into()));
        assert_eq!(parse_expr("if + 1", &["let"], &Sexp).unwrap(), "(+ if 1)");
    }

    #[test]
    fn tokens_one_by_one() {
        let mut p = Parser::new("let x = y;", &["let"]).unwrap();
        assert!(p.ident().is_err(), "a keyword is not a name");
        assert!(p.keyword("let"));
        assert_eq!(p.ident().unwrap(), ("x".into(), 4));
        assert_eq!((p.peek2(), p.pos()), (Some(&Tok::Ident("y".into())), 6));
        assert!(!p.eat(";") && p.eat("="));
        assert_eq!(p.expect(";").unwrap_err().msg, "expected ';', found 'y'");
        assert_eq!(p.finish("end of input").unwrap_err(), Error::at(8, "expected end of input, found 'y'"));
        p.ident().unwrap();
        p.expect(";").unwrap();
        assert_eq!((p.finish("x"), p.pos()), (Ok(()), 10));
        assert_eq!(p.unexpected("more").msg, "expected more, found end of input");
    }
}
