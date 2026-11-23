//! Translates semantics into Rust: expressions of the word type, and
//! statements whose assignments the caller spells out. Wrapping arithmetic
//! matches the semantics; comparisons give 0 or 1.

use super::rust::{ident, uint};
use crate::sem::ast::{BinOp, Expr, Place, Stmt, UnOp};
use crate::spec::{Format, Isa};
use std::fmt::Write;

pub struct Types {
    /// Word, signed word, and address types.
    pub w: &'static str,
    pub s: &'static str,
    pub a: &'static str,
}

pub fn signed(bits: u32) -> &'static str {
    match bits {
        8 => "i8",
        16 => "i16",
        32 => "i32",
        _ => "i64",
    }
}

/// Rust code, and whether it can be used as an operand without parentheses.
pub struct Code(pub String, pub bool);

impl Code {
    /// The code, parenthesized unless it is atomic.
    pub fn atom(&self) -> String {
        if self.1 { self.0.clone() } else { format!("({})", self.0) }
    }
}

/// `code as to`, or just `code` when the types match.
pub fn cast(code: Code, from: &str, to: &str) -> String {
    if from == to { code.0 } else { format!("{} as {to}", code.atom()) }
}

/// What semantics are translated against.
pub struct Cx<'a> {
    pub ty: &'a Types,
    /// How to read a name; `None` for a `let` temporary.
    pub name: &'a dyn Fn(&str) -> Option<Code>,
    /// How to read an element of an array, given the index's code.
    pub element: &'a dyn Fn(&str, Code) -> Code,
}

/// How an instruction of `format` reads a name: `pc`, registers, and state
/// registers from `self`, the state before the instruction; immediates
/// from the operand, sign-extended if the field is signed.
pub fn instruction_name(isa: &Isa, format: &Format, ty: &Types, n: &str) -> Option<Code> {
    let w = ty.w;
    if n == "pc" {
        return Some(Code(cast(Code("self.pc".into(), true), ty.a, w), ty.a == w));
    }
    if isa.state.iter().any(|r| r.name == n) {
        return Some(Code(format!("self.{}", ident(n)), true));
    }
    let f = format.fields.iter().find(|f| f.name == n)?;
    Some(match &f.regfile {
        // Registers are one word wide, so they need no cast.
        Some(file) => Code(format!("self.{}[{} as usize]", ident(file), ident(n)), true),
        None => {
            let value = Code(cast(Code(ident(n), true), uint(f.width), w), uint(f.width) == w);
            if f.signed { Code(format!("sext({}, {})", value.0, f.width), true) } else { value }
        }
    })
}

impl Cx<'_> {
    /// Translates `stmts`; `assign` spells out an assignment of a value to a
    /// place, given this translator to translate addresses and indexes.
    pub fn block(&self, o: &mut String, stmts: &[Stmt], depth: usize, assign: &dyn Fn(&Cx, &Place, Code) -> String) {
        let pad = "    ".repeat(depth);
        for s in stmts {
            match s {
                Stmt::Let { name, value, .. } => {
                    writeln!(o, "{pad}let l_{name}: {} = {};", self.ty.w, self.expr(value).0).unwrap();
                }
                Stmt::Assign { place, value } => writeln!(o, "{pad}{}", assign(self, place, self.expr(value))).unwrap(),
                Stmt::If { cond, then, els } => {
                    self.if_chain(o, &format!("{pad}if"), cond, then, els, depth, assign);
                    writeln!(o, "{pad}}}").unwrap();
                }
            }
        }
    }

    /// `lead cond { then } else ...`, without the final `}`; an `else`
    /// holding only another `if` continues as `else if`.
    #[allow(clippy::too_many_arguments)]
    fn if_chain(
        &self,
        o: &mut String,
        lead: &str,
        cond: &Expr,
        then: &[Stmt],
        els: &[Stmt],
        depth: usize,
        assign: &dyn Fn(&Cx, &Place, Code) -> String,
    ) {
        let pad = "    ".repeat(depth);
        writeln!(o, "{lead} {} != 0 {{", self.expr(cond).atom()).unwrap();
        self.block(o, then, depth + 1, assign);
        match els {
            [] => {}
            [Stmt::If { cond, then, els }] => {
                self.if_chain(o, &format!("{pad}}} else if"), cond, then, els, depth, assign)
            }
            _ => {
                writeln!(o, "{pad}}} else {{").unwrap();
                self.block(o, els, depth + 1, assign);
            }
        }
    }

    pub fn expr(&self, e: &Expr) -> Code {
        let (w, s) = (self.ty.w, self.ty.s);
        match e {
            Expr::Int(n, _) => Code(if *n < 256 { format!("{n}{w}") } else { format!("{n:#x}{w}") }, true),
            Expr::Name(n, _) => (self.name)(n).unwrap_or(Code(format!("l_{n}"), true)),
            Expr::Mem { bits, addr, .. } => {
                Code(format!("load{bits}({}, bus)", cast(self.expr(addr), w, self.ty.a)), true)
            }
            Expr::Index { name, index, .. } => (self.element)(name, self.expr(index)),
            Expr::Unary(UnOp::Neg, x) => Code(format!("{}.wrapping_neg()", self.expr(x).atom()), true),
            Expr::Unary(UnOp::Not, x) => Code(format!("!{}", self.expr(x).atom()), false),
            Expr::Binary(op, a, b) => {
                let (a, b) = (self.expr(a), self.expr(b));
                let infix = |sym: &str| Code(format!("{} {sym} {}", a.atom(), b.atom()), false);
                let call = |f: &str| Code(format!("{f}({}, {})", a.0, b.0), true);
                let cmp = |sym: &str, signed: bool| {
                    let (a, b) = if signed {
                        (format!("({} as {s})", a.atom()), format!("({} as {s})", b.atom()))
                    } else {
                        (a.atom(), b.atom())
                    };
                    Code(format!("({a} {sym} {b}) as {w}"), false)
                };
                match op {
                    BinOp::Add => Code(format!("{}.wrapping_add({})", a.atom(), b.0), true),
                    BinOp::Sub => Code(format!("{}.wrapping_sub({})", a.atom(), b.0), true),
                    BinOp::And => infix("&"),
                    BinOp::Or => infix("|"),
                    BinOp::Xor => infix("^"),
                    BinOp::Shl => call("shl"),
                    BinOp::ShrU => call("shru"),
                    BinOp::ShrS => call("shrs"),
                    BinOp::Eq => cmp("==", false),
                    BinOp::Ne => cmp("!=", false),
                    BinOp::LtU => cmp("<", false),
                    BinOp::LeU => cmp("<=", false),
                    BinOp::GtU => cmp(">", false),
                    BinOp::GeU => cmp(">=", false),
                    BinOp::LtS => cmp("<", true),
                    BinOp::LeS => cmp("<=", true),
                    BinOp::GtS => cmp(">", true),
                    BinOp::GeS => cmp(">=", true),
                }
            }
            Expr::Cond(c, a, b) => {
                // A conditional in the else branch continues as `else if`.
                let els = match **b {
                    Expr::Cond(..) => self.expr(b).0,
                    _ => format!("{{ {} }}", self.expr(b).0),
                };
                Code(format!("if {} != 0 {{ {} }} else {els}", self.expr(c).atom(), self.expr(a).0), false)
            }
        }
    }
}

/// The helper functions the translated operators call, for words of type
/// `w` (signed `s`) and `bits` bits. A user may not need all of them.
pub fn helpers(w: &str, s: &str, bits: u32) -> String {
    format!(
        r#"
// Helpers for the operators above; not every user needs all of them.

/// Sign-extends the low `bits` bits of `v`.
#[allow(dead_code)]
fn sext(v: {w}, bits: u32) -> {w} {{
    let unused = {w}::BITS - bits;
    (((v << unused) as {s}) >> unused) as {w}
}}

/// Shifts left; shifting by the word width or more gives 0.
#[allow(dead_code)]
fn shl(a: {w}, b: {w}) -> {w} {{
    if b >= {bits} {{ 0 }} else {{ a << b }}
}}

/// Shifts right, filling with zeros.
#[allow(dead_code)]
fn shru(a: {w}, b: {w}) -> {w} {{
    if b >= {bits} {{ 0 }} else {{ a >> b }}
}}

/// Shifts right, copying the sign bit.
#[allow(dead_code)]
fn shrs(a: {w}, b: {w}) -> {w} {{
    (a as {s} >> b.min({})) as {w}
}}
"#,
        bits - 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sem::parse::parse_expr;
    use crate::testing::wide;

    /// `src` translated in the context of format `fmt` of `wide`.
    fn rust(fmt: &str, src: &str) -> String {
        let isa = wide();
        let ty = Types { w: "u32", s: "i32", a: "u32" };
        let format = isa.format(fmt).unwrap();
        let name = |n: &str| instruction_name(&isa, format, &ty, n);
        let element = |n: &str, i: Code| Code(format!("{n}[{}]", i.0), true);
        Cx { ty: &ty, name: &name, element: &element }.expr(&parse_expr(src).unwrap()).0
    }

    #[test]
    fn operands() {
        assert_eq!(rust("R", "rs1"), "self.x[rs1 as usize]");
        assert_eq!(rust("FX", "imm"), "sext(imm, 18)");
        assert_eq!(rust("M", "off"), "sext(off as u32, 12)");
        assert_eq!(rust("M", "k"), "k as u32");
        assert_eq!(rust("N", "pc"), "self.pc");
        assert_eq!(rust("N", "300"), "0x12cu32");
    }

    #[test]
    fn arithmetic_wraps() {
        assert_eq!(rust("R", "rs1 - -rs2"), "self.x[rs1 as usize].wrapping_sub(self.x[rs2 as usize].wrapping_neg())");
    }

    #[test]
    fn operands_are_parenthesized_only_when_needed() {
        assert_eq!(rust("M", "(k & 1) | ~k"), "((k as u32) & 1u32) | (!(k as u32))");
        assert_eq!(rust("M", "k + 1"), "(k as u32).wrapping_add(1u32)");
    }

    #[test]
    fn signedness_comes_from_the_operator() {
        assert_eq!(rust("R", "rs1 <u rs2"), "(self.x[rs1 as usize] < self.x[rs2 as usize]) as u32");
        assert_eq!(rust("R", "rs1 <s rs2"), "((self.x[rs1 as usize] as i32) < (self.x[rs2 as usize] as i32)) as u32");
        assert_eq!(rust("R", "rs1 >>s rs2"), "shrs(self.x[rs1 as usize], self.x[rs2 as usize])");
    }

    #[test]
    fn memory_and_conditionals() {
        assert_eq!(rust("M", "mem8[rs1 + off]"), "load8(self.x[rs1 as usize].wrapping_add(sext(off as u32, 12)), bus)");
        assert_eq!(rust("M", "k ? 1 : 2"), "if (k as u32) != 0 { 1u32 } else { 2u32 }");
        assert_eq!(
            rust("M", "k ? 1 : rd ? 2 : 3"),
            "if (k as u32) != 0 { 1u32 } else if self.x[rd as usize] != 0 { 2u32 } else { 3u32 }"
        );
    }
}
