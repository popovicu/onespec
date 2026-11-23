//! Turns OSA source into functions, over the shared expression parser of
//! `onespec_expr`.
//!
//! The grammar, in EBNF (`expr` is the shared expression grammar, with
//! `operand` as its operands):
//!
//! ```text
//! program = { func | global } ;
//! global  = "var" NAME [ ":" type ] [ "=" expr ] ";" ;
//! func    = [ "interrupt" ] "fn" NAME "(" [ param { "," param } ] ")" block ;
//! param   = NAME [ ":" "*" elem ] ;
//! block   = "{" { stmt } "}" ;
//! stmt    = "var" NAME [ ":" type ] [ "=" expr ] ";"
//!         | "if" expr block [ "else" ( block | stmt ) ]   (* stmt: another if *)
//!         | "while" expr block
//!         | "break" ";"
//!         | "return" [ expr ] ";"
//!         | expr [ "=" expr ] ";" ;
//! type    = "word" | "*" elem | elem "[" INT "]" ;
//! elem    = "word" | "u8" | "u16" | "u32" | "u64" ;
//! operand = ( INT | STRING | "*" unary | "&" NAME | NAME [ "(" [ expr { "," expr } ] ")" ] ) { "[" expr "]" } ;
//! ```

use crate::ast::{BinOp, Elem, Expr, Func, Global, Program, Stmt, Ty, UnOp};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use onespec_expr::Error;
use onespec_expr::lex::Tok;
use onespec_expr::parse::{Grammar, Parser};

/// Words a name cannot be.
const KEYWORDS: &[&str] = &["fn", "interrupt", "var", "if", "else", "while", "break", "return"];

pub fn parse(src: &str) -> Result<Program, Error> {
    let mut p = Parser::new(src, KEYWORDS)?;
    let mut program = Program::default();
    while p.peek().is_some() {
        if p.keyword("var") {
            let (name, pos, ty, init) = var(&mut p)?;
            p.expect(";")?;
            program.globals.push(Global { name, pos, ty, init });
        } else {
            program.funcs.push(func(&mut p)?);
        }
    }
    Ok(program)
}

/// What follows `var`: a name, its type, and its initial value.
fn var(p: &mut Parser) -> Result<(String, usize, Ty, Option<Expr>), Error> {
    let (name, pos) = p.ident()?;
    let ty = if p.eat(":") { ty(p)? } else { Ty::Word };
    let init = if p.eat("=") { Some(p.expr(&Osa)?) } else { None };
    Ok((name, pos, ty, init))
}

fn func(p: &mut Parser) -> Result<Func, Error> {
    let interrupt = p.keyword("interrupt");
    if !p.keyword("fn") {
        return Err(p.unexpected("'fn' or 'var'"));
    }
    let (name, pos) = p.ident()?;
    p.expect("(")?;
    let mut params = Vec::new();
    while !p.eat(")") {
        if !params.is_empty() {
            p.expect(",")?;
        }
        let (name, pos) = p.ident()?;
        let ty = if p.eat(":") {
            p.expect("*")?;
            Ty::Ptr(elem(p)?)
        } else {
            Ty::Word
        };
        params.push((name, pos, ty));
    }
    Ok(Func { name, pos, interrupt, params, body: block(p)? })
}

fn elem(p: &mut Parser) -> Result<Elem, Error> {
    let pos = p.pos();
    let (name, _) = p.ident().map_err(|_| p.unexpected("a type"))?;
    match name.as_str() {
        "word" => Ok(Elem::Word),
        "u8" => Ok(Elem::U(8)),
        "u16" => Ok(Elem::U(16)),
        "u32" => Ok(Elem::U(32)),
        "u64" => Ok(Elem::U(64)),
        _ => Err(Error::at(pos, "expected word, u8, u16, u32, or u64")),
    }
}

fn ty(p: &mut Parser) -> Result<Ty, Error> {
    if p.eat("*") {
        return Ok(Ty::Ptr(elem(p)?));
    }
    let e = elem(p)?;
    if !p.eat("[") {
        return match e {
            Elem::Word => Ok(Ty::Word),
            Elem::U(_) => Err(p.unexpected("'[': a plain variable is a word")),
        };
    }
    let (count, _) = p.int().ok_or_else(|| p.unexpected("an array length"))?;
    p.expect("]")?;
    Ok(Ty::Array(e, count))
}

fn block(p: &mut Parser) -> Result<Vec<Stmt>, Error> {
    p.expect("{")?;
    let mut stmts = Vec::new();
    while !p.eat("}") {
        stmts.push(stmt(p)?);
    }
    Ok(stmts)
}

fn stmt(p: &mut Parser) -> Result<Stmt, Error> {
    let pos = p.pos();
    let s = if p.keyword("var") {
        let (name, pos, ty, init) = var(p)?;
        Stmt::Var { name, pos, ty, init }
    } else if p.keyword("if") {
        let cond = p.expr(&Osa)?;
        let then = block(p)?;
        let els = match (p.keyword("else"), p.peek()) {
            (false, _) => vec![],
            (true, Some(Tok::Ident(k))) if k == "if" => vec![stmt(p)?],
            (true, _) => block(p)?,
        };
        return Ok(Stmt::If { cond, then, els });
    } else if p.keyword("while") {
        let cond = p.expr(&Osa)?;
        return Ok(Stmt::While { cond, body: block(p)? });
    } else if p.keyword("break") {
        Stmt::Break(pos)
    } else if p.keyword("return") {
        Stmt::Return(if p.at_op(";") { None } else { Some(p.expr(&Osa)?) }, pos)
    } else {
        let e = p.expr(&Osa)?;
        if p.eat("=") { Stmt::Assign { target: e, value: p.expr(&Osa)? } } else { Stmt::Expr(e) }
    };
    p.expect(";")?;
    Ok(s)
}

/// OSA's operands, for the shared expression grammar.
struct Osa;

impl Grammar for Osa {
    type Expr = Expr;

    fn operand(&self, p: &mut Parser) -> Result<Expr, Error> {
        let pos = p.pos();
        let mut e = if let Some((n, pos)) = p.int() {
            Expr::Int(n, pos)
        } else if let Some(Tok::Str(s)) = p.peek() {
            let e = Expr::Str(s.clone(), pos);
            p.skip();
            e
        } else if p.eat("*") {
            Expr::Deref(Box::new(p.unary(self)?), pos)
        } else if p.eat("&") {
            Expr::AddrOf(p.ident()?.0, pos)
        } else {
            let (name, pos) = p.ident().map_err(|_| p.unexpected("an expression"))?;
            if p.eat("(") { Expr::Call { name, pos, args: args(p)? } } else { Expr::Name(name, pos) }
        };
        while p.at_op("[") {
            let pos = p.pos();
            p.expect("[")?;
            let index = p.expr(self)?;
            p.expect("]")?;
            e = Expr::Index(Box::new(e), Box::new(index), pos);
        }
        Ok(e)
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

/// A call's arguments, after its `(`.
fn args(p: &mut Parser) -> Result<Vec<Expr>, Error> {
    let mut args = Vec::new();
    while !p.eat(")") {
        if !args.is_empty() {
            p.expect(",")?;
        }
        args.push(p.expr(&Osa)?);
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::{String, ToString};

    /// Parses `src` and prints it back, one global or function per line.
    fn ok(src: &str) -> String {
        let p = parse(src).unwrap();
        let globals = p.globals.iter().map(|g| g.to_string());
        globals.chain(p.funcs.iter().map(|f| f.to_string())).collect::<Vec<_>>().join("\n")
    }

    fn err(src: &str) -> (usize, String) {
        let e = parse(src).unwrap_err();
        (e.pos, e.msg)
    }

    #[test]
    fn functions_and_parameters() {
        assert_eq!(ok("fn f() {} fn g(a, s: *u8) { return a; }"), "fn f() { }\nfn g(a: word, s: *u8) { return a; }");
        assert_eq!(ok("interrupt fn tick() { }"), "interrupt fn tick() { }");
        assert_eq!(err("interrupt var x;"), (10, "expected 'fn' or 'var', found 'var'".into()));
    }

    #[test]
    fn statements() {
        assert_eq!(
            ok("fn f(n) { var i = 0; var buf: u8[4]; while i <u n { if i == 2 { break; } i = i + 1; } f(i); return; }"),
            "fn f(n: word) { var i: word = 0; var buf: u8[4]; \
             while (<u i n) { if (== i 2) { break; } i = (+ i 1); } (f i); return; }"
        );
        assert_eq!(
            ok("fn f(a) { if a { } else if a == 1 { } else { a = 2; } }"),
            "fn f(a: word) { if a { } else { if (== a 1) { } else { a = 2; } } }"
        );
    }

    #[test]
    fn pointers() {
        assert_eq!(
            ok("fn f(p: *word) { var c: *u8 = 0xff00; *c = 'A'; p[1] = *p + 1; var x = &x; return *(p + 1); }"),
            "fn f(p: *word) { var c: *u8 = 65280; (* c) = 65; p[1] = (+ (* p) 1); var x: word = (& x); \
             return (* (+ p 1)); }"
        );
        assert_eq!(
            ok("fn f(p: *word) { return -*p & g(p, 2)[0]; }"),
            "fn f(p: *word) { return (& (- (* p)) (g p 2)[0]); }"
        );
    }

    #[test]
    fn globals_and_strings() {
        assert_eq!(
            ok("var n = 3; fn main() { puts(\"hi\\n\"); } var s: *u8 = \"a\";"),
            "var n: word = 3;\nvar s: *u8 = \"a\";\nfn main() { (puts \"hi\\n\"); }"
        );
    }

    #[test]
    fn errors_point_at_the_problem() {
        assert_eq!(err("x;"), (0, "expected 'fn' or 'var', found 'x'".into()));
        assert_eq!(err("fn f(a b) {}"), (7, "expected ',', found 'b'".into()));
        assert_eq!(err("fn f() { x = 1 }"), (15, "expected ';', found '}'".into()));
        assert_eq!(err("fn f() { var x: u8; }"), (18, "expected '[': a plain variable is a word, found ';'".into()));
        assert_eq!(err("fn f() { var x: i8; }"), (16, "expected word, u8, u16, u32, or u64".into()));
        assert_eq!(err("fn f(p: u8) {}"), (8, "expected '*', found 'u8'".into()));
        assert_eq!(err("fn f() { return a < b; }"), (18, "'<' needs a signedness: use '<s' or '<u'".into()));
        assert_eq!(err("fn while() {}"), (3, "expected a name, found 'while'".into()));
    }
}
