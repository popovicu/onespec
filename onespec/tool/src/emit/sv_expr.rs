//! Translates semantics into SystemVerilog: expressions of `w` bits, and
//! statements for an `always_comb` block, whose assignments and memory
//! reads the caller spells out. Every value is a `w`-bit word; operators
//! follow the semantics language (wrapping, shifts by the width or more
//! give 0 or the sign, comparisons give 0 or 1).

use crate::sem::ast::{BinOp, Expr, Place, Stmt, UnOp};
use std::fmt::Write;

/// What semantics are translated against.
pub struct Sv<'a> {
    pub w: u32,
    /// How to read a name; `None` for a `let` temporary (`l_<name>`).
    pub name: &'a dyn Fn(&str) -> Option<String>,
    /// How to read `memN[addr]`: the loaded value, given N and the address.
    pub load: &'a dyn Fn(u32, &str) -> String,
    /// How to read an element of an array, given its index.
    pub element: &'a dyn Fn(&str, &str) -> String,
    /// Lines that ask for `memN[addr]` to be read, given N and the
    /// address; emitted before the statement that reads it.
    pub request: &'a dyn Fn(u32, &str) -> String,
}

impl Sv<'_> {
    /// A `w`-bit expression, always parenthesized where it matters.
    pub fn expr(&self, e: &Expr) -> String {
        let w = self.w;
        match e {
            Expr::Int(n, _) => format!("{w}'h{n:x}"),
            Expr::Name(n, _) => (self.name)(n).unwrap_or(format!("l_{n}")),
            Expr::Mem { bits, addr, .. } => (self.load)(*bits, &self.expr(addr)),
            Expr::Index { name, index, .. } => (self.element)(name, &self.expr(index)),
            Expr::Unary(UnOp::Neg, x) => format!("(-{})", self.expr(x)),
            Expr::Unary(UnOp::Not, x) => format!("(~{})", self.expr(x)),
            Expr::Binary(op, a, b) => {
                let (a, b) = (self.expr(a), self.expr(b));
                let bool = |c: String| format!("{w}'({c})");
                match op {
                    BinOp::Add => format!("({a} + {b})"),
                    BinOp::Sub => format!("({a} - {b})"),
                    BinOp::And => format!("({a} & {b})"),
                    BinOp::Or => format!("({a} | {b})"),
                    BinOp::Xor => format!("({a} ^ {b})"),
                    BinOp::Shl => format!("({a} << {b})"),
                    BinOp::ShrU => format!("({a} >> {b})"),
                    BinOp::ShrS => format!("$unsigned($signed({a}) >>> {b})"),
                    BinOp::Eq => bool(format!("{a} == {b}")),
                    BinOp::Ne => bool(format!("{a} != {b}")),
                    BinOp::LtU => bool(format!("{a} < {b}")),
                    BinOp::LeU => bool(format!("{a} <= {b}")),
                    BinOp::GtU => bool(format!("{a} > {b}")),
                    BinOp::GeU => bool(format!("{a} >= {b}")),
                    BinOp::LtS => bool(format!("$signed({a}) < $signed({b})")),
                    BinOp::LeS => bool(format!("$signed({a}) <= $signed({b})")),
                    BinOp::GtS => bool(format!("$signed({a}) > $signed({b})")),
                    BinOp::GeS => bool(format!("$signed({a}) >= $signed({b})")),
                }
            }
            // A sized zero: a bare 0 is 32 bits, and would widen the
            // condition, keeping bits the word wraps away.
            Expr::Cond(c, a, b) => format!("({} != {w}'h0 ? {} : {})", self.expr(c), self.expr(a), self.expr(b)),
        }
    }

    /// `stmts` at `depth`; `assign` spells out an assignment of a value to
    /// a place, given this translator.
    pub fn block(&self, o: &mut String, stmts: &[Stmt], depth: usize, assign: &dyn Fn(&Sv, &Place, String) -> String) {
        let pad = "    ".repeat(depth);
        for s in stmts {
            let direct: Vec<&Expr> = match s {
                Stmt::Let { value, .. } => vec![value],
                Stmt::Assign { place: Place::Mem { addr, .. }, value } => vec![addr, value],
                Stmt::Assign { place: Place::Index { index, .. }, value } => vec![index, value],
                Stmt::Assign { value, .. } => vec![value],
                Stmt::If { cond, .. } => vec![cond],
            };
            let mut reads = Vec::new();
            direct.into_iter().for_each(|e| mems(e, &mut reads));
            for (bits, addr) in reads {
                for line in (self.request)(bits, &self.expr(addr)).lines() {
                    writeln!(o, "{pad}{line}").unwrap();
                }
            }
            match s {
                Stmt::Let { name, value, .. } => writeln!(o, "{pad}l_{name} = {};", self.expr(value)).unwrap(),
                Stmt::Assign { place, value } => {
                    for line in assign(self, place, self.expr(value)).lines() {
                        writeln!(o, "{pad}{line}").unwrap();
                    }
                }
                Stmt::If { cond, then, els } => {
                    writeln!(o, "{pad}if ({} != {}'h0) begin", self.expr(cond), self.w).unwrap();
                    self.block(o, then, depth + 1, assign);
                    if !els.is_empty() {
                        writeln!(o, "{pad}end else begin").unwrap();
                        self.block(o, els, depth + 1, assign);
                    }
                    writeln!(o, "{pad}end").unwrap();
                }
            }
        }
    }
}

/// The memory reads in `e`: N and the address of each `memN[addr]`.
fn mems<'e>(e: &'e Expr, out: &mut Vec<(u32, &'e Expr)>) {
    match e {
        Expr::Mem { bits, addr, .. } => {
            mems(addr, out);
            out.push((*bits, addr));
        }
        Expr::Index { index: x, .. } | Expr::Unary(_, x) => mems(x, out),
        Expr::Binary(_, a, b) => {
            mems(a, out);
            mems(b, out);
        }
        Expr::Cond(c, a, b) => [c, a, b].into_iter().for_each(|x| mems(x, out)),
        Expr::Int(..) | Expr::Name(..) => {}
    }
}

/// Every `let` temporary `stmts` declare, for declaring them once.
pub fn lets(stmts: &[Stmt], out: &mut Vec<String>) {
    for s in stmts {
        match s {
            Stmt::Let { name, .. } if !out.contains(name) => out.push(name.clone()),
            Stmt::If { then, els, .. } => {
                lets(then, out);
                lets(els, out);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sem::parse::{parse, parse_expr};

    fn sv(src: &str) -> String {
        let name = |n: &str| (n != "t").then(|| format!("r_{n}"));
        let load = |bits: u32, addr: &str| format!("load{bits}({addr})");
        let element = |n: &str, i: &str| format!("{n}[{i}]");
        let request = |_: u32, _: &str| String::new();
        Sv { w: 16, name: &name, load: &load, element: &element, request: &request }.expr(&parse_expr(src).unwrap())
    }

    #[test]
    fn expressions() {
        assert_eq!(sv("a + 10"), "(r_a + 16'ha)");
        assert_eq!(sv("a >>s b"), "$unsigned($signed(r_a) >>> r_b)");
        assert_eq!(sv("a <s -1"), "16'($signed(r_a) < $signed((-16'h1)))");
        assert_eq!(sv("t == 0 ? ~a : mem8[b]"), "(16'(l_t == 16'h0) != 16'h0 ? (~r_a) : load8(r_b))");
        assert_eq!(sv("bytes[a]"), "bytes[r_a]");
    }

    #[test]
    fn statements() {
        let name = |n: &str| Some(n.to_string());
        let load = |_: u32, _: &str| String::new();
        let element = |_: &str, _: &str| String::new();
        let request = |bits: u32, addr: &str| format!("read{bits} = {addr};");
        let t = Sv { w: 8, name: &name, load: &load, element: &element, request: &request };
        let assign = |t: &Sv, p: &Place, v: String| match p {
            Place::Name(n, _) => format!("next_{n} = {v};"),
            Place::Mem { addr, .. } => format!("store = 1'b1;\nstore_addr = {};", t.expr(addr)),
            Place::Index { .. } => unreachable!(),
        };
        let mut o = String::new();
        let stmts = parse("let s = a; if s { pc <- 1 } else { mem8[a] <- s; pc <- mem16[s] }").unwrap();
        t.block(&mut o, &stmts, 1, &assign);
        assert_eq!(
            o,
            "    l_s = a;\n    if (s != 8'h0) begin\n        next_pc = 8'h1;\n    end else begin\n        \
             store = 1'b1;\n        store_addr = a;\n        read16 = s;\n        next_pc = ;\n    end\n"
        );
        let mut found = Vec::new();
        lets(&stmts, &mut found);
        assert_eq!(found, ["s"]);
    }
}
