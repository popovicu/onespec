//! Turns a semantics string into statements, over the shared expression
//! parser of `onespec_expr`.
//!
//! The grammar, in EBNF (`expr` is the shared expression grammar, with
//! `operand` as its operands):
//!
//! ```text
//! body    = [ stmt { ";" stmt } [ ";" ] ] ;
//! stmt    = "let" NAME "=" expr
//!         | place "<-" expr
//!         | "if" expr block [ "else" ( block | stmt ) ] ;  (* stmt: another if *)
//! block   = "{" body "}" ;
//! place   = indexed | NAME ;
//! operand = INT | indexed | NAME ;
//! indexed = NAME "[" expr "]" ;     (* memory if NAME is mem8, mem16, ...; else an array *)
//! ```

use super::Error;
use super::ast::{BinOp, Expr, Place, Stmt, UnOp, mem_bits};
use onespec_expr::lex::Tok;
use onespec_expr::parse::{Grammar, Parser};

/// Words a name cannot be.
const KEYWORDS: &[&str] = &["if", "else", "let"];

pub fn parse(src: &str) -> Result<Vec<Stmt>, Error> {
    let mut p = Parser::new(src, KEYWORDS)?;
    let stmts = block(&mut p)?;
    p.finish("';' or end of input")?;
    Ok(stmts)
}

/// Parses a single expression, e.g. "rs1 + imm".
pub fn parse_expr(src: &str) -> Result<Expr, Error> {
    onespec_expr::parse::parse_expr(src, KEYWORDS, &Semantics)
}

/// The semantics language's operands, for the shared expression grammar.
struct Semantics;

impl Grammar for Semantics {
    type Expr = Expr;

    fn operand(&self, p: &mut Parser) -> Result<Expr, Error> {
        if let Some((n, pos)) = p.int() {
            return Ok(Expr::Int(n, pos));
        }
        match indexed(p)? {
            Some(Indexed::Mem(bits, pos, addr)) => return Ok(Expr::Mem { bits, pos, addr: Box::new(addr) }),
            Some(Indexed::Index(name, pos, index)) => return Ok(Expr::Index { name, pos, index: Box::new(index) }),
            None => {}
        }
        let (name, pos) = p.ident().map_err(|_| p.unexpected("an expression"))?;
        Ok(Expr::Name(name, pos))
    }

    fn unary(&self, op: UnOp, x: Expr) -> Expr {
        Expr::Unary(op, Box::new(x))
    }

    fn binary(&self, op: BinOp, a: Expr, b: Expr) -> Expr {
        Expr::Binary(op, Box::new(a), Box::new(b))
    }

    fn cond(&self, c: Expr, a: Expr, b: Expr) -> Expr {
        Expr::Cond(Box::new(c), Box::new(a), Box::new(b))
    }
}

/// `memN[addr]` or `name[index]`, with the position of the name.
enum Indexed {
    Mem(u32, usize, Expr),
    Index(String, usize, Expr),
}

/// `memN[addr]` or `name[index]`, if that is what comes next.
fn indexed(p: &mut Parser) -> Result<Option<Indexed>, Error> {
    let name = match (p.peek(), p.peek2()) {
        (Some(Tok::Ident(s)), Some(Tok::Op("["))) if p.is_name(s) => s.clone(),
        _ => return Ok(None),
    };
    let pos = p.pos();
    p.ident()?;
    p.expect("[")?;
    let index = p.expr(&Semantics)?;
    p.expect("]")?;
    Ok(Some(match mem_bits(&name) {
        Some(bits) => Indexed::Mem(bits, pos, index),
        None => Indexed::Index(name, pos, index),
    }))
}

/// Statements separated by ';', up to '}' or the end of input.
fn block(p: &mut Parser) -> Result<Vec<Stmt>, Error> {
    let mut stmts = Vec::new();
    while p.peek().is_some() && !p.at_op("}") {
        stmts.push(stmt(p)?);
        if !p.eat(";") {
            break;
        }
    }
    Ok(stmts)
}

fn braced(p: &mut Parser) -> Result<Vec<Stmt>, Error> {
    p.expect("{")?;
    let stmts = block(p)?;
    p.expect("}")?;
    Ok(stmts)
}

fn stmt(p: &mut Parser) -> Result<Stmt, Error> {
    if p.keyword("if") {
        let cond = p.expr(&Semantics)?;
        let then = braced(p)?;
        let els = match (p.keyword("else"), p.peek()) {
            (false, _) => vec![],
            (true, Some(Tok::Ident(k))) if k == "if" => vec![stmt(p)?],
            (true, _) => braced(p)?,
        };
        return Ok(Stmt::If { cond, then, els });
    }
    if p.keyword("let") {
        let (name, pos) = p.ident()?;
        p.expect("=")?;
        return Ok(Stmt::Let { name, pos, value: p.expr(&Semantics)? });
    }
    let place = match indexed(p)? {
        Some(Indexed::Mem(bits, pos, addr)) => Place::Mem { bits, pos, addr },
        Some(Indexed::Index(name, pos, index)) => Place::Index { name, pos, index },
        None => {
            let (name, pos) = p.ident()?;
            Place::Name(name, pos)
        }
    };
    p.expect("<-")?;
    Ok(Stmt::Assign { place, value: p.expr(&Semantics)? })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sem::ast::body;

    /// Parses and prints back in S-expression form.
    fn p(src: &str) -> String {
        body(&parse(src).unwrap())
    }

    fn err(src: &str) -> (usize, String) {
        let e = parse(src).unwrap_err();
        (e.pos, e.msg)
    }

    #[test]
    fn assignments() {
        assert_eq!(p("rd <- rs1 + imm; pc <- pc + 2"), "rd <- (+ rs1 imm); pc <- (+ pc 2)");
    }

    #[test]
    fn memory_writes() {
        assert_eq!(p("mem8[a] <- b"), "mem8[a] <- b");
        assert_eq!(p("mem <- 1"), "mem <- 1");
        assert_eq!(p("bytes[offset] <- value"), "bytes[offset] <- value");
    }

    #[test]
    fn if_else() {
        assert_eq!(p("if a == 0 { pc <- b } else { pc <- c }"), "if (== a 0) { pc <- b } else { pc <- c }");
        assert_eq!(p("if a { x <- 1; y <- 2 }"), "if a { x <- 1; y <- 2 } else {  }");
        assert_eq!(
            p("if a { x <- 1 } else if b { x <- 2 } else { x <- 3 }"),
            "if a { x <- 1 } else { if b { x <- 2 } else { x <- 3 } }"
        );
    }

    #[test]
    fn let_and_trailing_semicolon() {
        assert_eq!(p("let t = a + 1; pc <- t;"), "let t = (+ a 1); pc <- t");
    }

    #[test]
    fn errors_point_at_the_problem() {
        assert_eq!(err("rd <- "), (6, "expected an expression, found end of input".into()));
        assert_eq!(err("rd = 1"), (3, "expected '<-', found '='".into()));
        assert_eq!(err("rd <- 1 pc <- 2"), (8, "expected ';' or end of input, found 'pc'".into()));
        assert_eq!(err("if a { pc <- 1"), (14, "expected '}', found end of input".into()));
        assert_eq!(err("x <- a == b == c"), (12, "comparisons cannot be chained; add parentheses".into()));
        assert_eq!(err("let if = 1"), (4, "expected a name, found 'if'".into()));
        assert_eq!(err("x <- a < b"), (7, "'<' needs a signedness: use '<s' or '<u'".into()));
    }
}
