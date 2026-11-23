//! A checked semantics body as JSON, for tools outside OneSpec. Each name
//! is resolved: `{"pc": true}`, `{"reg": "rs1", "file": "x"}`,
//! `{"imm": "off", "width": 9, "signed": true}`, `{"state": "ie"}` (a
//! state register), or `{"local": "t"}`.
//!
//! Statements: `{"assign": place, "value": e}` where a place is a name,
//! `{"mem": bits, "addr": e}`, or `{"index": "array", "at": e}`; `{"let": "t", "value": e}`; and
//! `{"if": e, "then": [...], "else": [...]}`.
//!
//! Expressions: names, `{"int": n}`, `{"mem": bits, "addr": e}`,
//! `{"index": "array", "at": e}`,
//! `{"op": "+", "a": e, "b": e}` with the operator as spelled in the
//! semantics, `{"op": "neg" | "not", "a": e}`, and
//! `{"cond": e, "then": e, "else": e}`.

use super::ast::{Expr, Place, Stmt, UnOp};
use crate::spec::{Field, State};
use serde_json::{Value, json};

/// What a body's names may be, besides `pc` and `let` temporaries.
pub struct Names<'a> {
    pub fields: &'a [Field],
    pub state: &'a [State],
}

pub fn body(f: &Names, stmts: &[Stmt]) -> Value {
    Value::Array(stmts.iter().map(|s| stmt(f, s)).collect())
}

fn stmt(f: &Names, s: &Stmt) -> Value {
    match s {
        Stmt::Let { name, value, .. } => json!({"let": name, "value": expr(f, value)}),
        Stmt::Assign { place: Place::Name(n, _), value } => json!({"assign": name(f, n), "value": expr(f, value)}),
        Stmt::Assign { place: Place::Mem { bits, addr, .. }, value } => {
            json!({"assign": {"mem": bits, "addr": expr(f, addr)}, "value": expr(f, value)})
        }
        Stmt::Assign { place: Place::Index { name, index, .. }, value } => {
            json!({"assign": {"index": name, "at": expr(f, index)}, "value": expr(f, value)})
        }
        Stmt::If { cond, then, els } => json!({"if": expr(f, cond), "then": body(f, then), "else": body(f, els)}),
    }
}

fn name(f: &Names, n: &str) -> Value {
    match f.fields.iter().find(|x| x.name == n) {
        _ if n == "pc" => json!({"pc": true}),
        Some(x) => match &x.regfile {
            Some(file) => json!({"reg": n, "file": file}),
            None => json!({"imm": n, "width": x.width, "signed": x.signed}),
        },
        None if f.state.iter().any(|r| r.name == n) => json!({"state": n}),
        None => json!({"local": n}),
    }
}

pub fn expr(f: &Names, e: &Expr) -> Value {
    match e {
        Expr::Int(n, _) => json!({"int": n}),
        Expr::Name(n, _) => name(f, n),
        Expr::Mem { bits, addr, .. } => json!({"mem": bits, "addr": expr(f, addr)}),
        Expr::Index { name, index, .. } => json!({"index": name, "at": expr(f, index)}),
        Expr::Unary(UnOp::Neg, a) => json!({"op": "neg", "a": expr(f, a)}),
        Expr::Unary(UnOp::Not, a) => json!({"op": "not", "a": expr(f, a)}),
        Expr::Binary(op, a, b) => json!({"op": op.spelling(), "a": expr(f, a), "b": expr(f, b)}),
        Expr::Cond(c, a, b) => json!({"cond": expr(f, c), "then": expr(f, a), "else": expr(f, b)}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sem::parse::parse;
    use crate::testing::{reg, wide};

    fn tree(fmt: &str, src: &str) -> Value {
        let isa = wide();
        let names = Names { fields: &isa.format(fmt).unwrap().fields, state: &[reg("flag", 0)] };
        body(&names, &parse(src).unwrap())
    }

    #[test]
    fn names_are_resolved() {
        let t = tree("M", "let t = rs1 + off; rd <- t; pc <- pc + k");
        assert_eq!(
            t[0],
            json!({"let": "t", "value": {"op": "+", "a": {"reg": "rs1", "file": "x"}, "b": {"imm": "off", "width": 12, "signed": true}}})
        );
        assert_eq!(t[1], json!({"assign": {"reg": "rd", "file": "x"}, "value": {"local": "t"}}));
        assert_eq!(t[2]["assign"], json!({"pc": true}));
        assert_eq!(
            tree("N", "flag <- flag; pc <- 0")[0],
            json!({"assign": {"state": "flag"}, "value": {"state": "flag"}})
        );
    }

    #[test]
    fn memory_branches_and_conditionals() {
        let t = tree("B", "if rs1 <s rs2 { mem8[rs1] <- -rs2 } else { pc <- 0 ? 1 : 2 }; pc <- 4");
        assert_eq!(t[0]["if"]["op"], "<s");
        assert_eq!(t[0]["then"][0]["assign"]["mem"], 8);
        assert_eq!(t[0]["then"][0]["value"]["op"], "neg");
        assert_eq!(t[0]["else"][0]["value"], json!({"cond": {"int": 0}, "then": {"int": 1}, "else": {"int": 2}}));
    }
}
