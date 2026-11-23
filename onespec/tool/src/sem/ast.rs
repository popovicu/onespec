//! The parsed form of a semantics string. Positions are byte offsets into
//! the source, kept where a later check may need to point at something.

pub use onespec_expr::ops::{BINARY_OPS, BinOp, UnOp};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    /// `let name = value`: a temporary, visible to later statements.
    Let { name: String, pos: usize, value: Expr },
    /// `place <- value`: a change to architectural state.
    Assign { place: Place, value: Expr },
    /// `if cond { then } else { els }`; `els` is empty without `else`.
    If { cond: Expr, then: Vec<Stmt>, els: Vec<Stmt> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Int(u64, usize),
    /// `pc`, an operand field, or a `let` temporary.
    Name(String, usize),
    Mem {
        bits: u32,
        pos: usize,
        addr: Box<Expr>,
    },
    /// `name[index]`: an element of an array.
    Index {
        name: String,
        pos: usize,
        index: Box<Expr>,
    },
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// `cond ? then : els`
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// `pc` or a register operand.
    Name(String, usize),
    /// `memN[addr]`: N bits of memory at a byte address.
    Mem { bits: u32, pos: usize, addr: Expr },
    /// `name[index]`: an element of an array.
    Index { name: String, pos: usize, index: Expr },
}

/// `memN` names N bits of memory; anything else is not a memory name.
pub fn mem_bits(name: &str) -> Option<u32> {
    name.strip_prefix("mem").filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()
}

/// Prints expressions as S-expressions, e.g. `(+ rs1 imm)`.
impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Expr::Int(n, _) => write!(f, "{n}"),
            Expr::Name(n, _) => write!(f, "{n}"),
            Expr::Mem { bits, addr, .. } => write!(f, "mem{bits}[{addr}]"),
            Expr::Index { name, index, .. } => write!(f, "{name}[{index}]"),
            Expr::Unary(op, x) => write!(f, "({} {x})", op.spelling()),
            Expr::Binary(op, a, b) => write!(f, "({} {a} {b})", op.spelling()),
            Expr::Cond(c, a, b) => write!(f, "(? {c} {a} {b})"),
        }
    }
}

impl fmt::Display for Stmt {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Stmt::Let { name, value, .. } => write!(f, "let {name} = {value}"),
            Stmt::Assign { place: Place::Name(n, _), value } => write!(f, "{n} <- {value}"),
            Stmt::Assign { place: Place::Mem { bits, addr, .. }, value } => write!(f, "mem{bits}[{addr}] <- {value}"),
            Stmt::Assign { place: Place::Index { name, index, .. }, value } => write!(f, "{name}[{index}] <- {value}"),
            Stmt::If { cond, then, els } => write!(f, "if {cond} {{ {} }} else {{ {} }}", body(then), body(els)),
        }
    }
}

/// Statements joined by "; ".
pub fn body(stmts: &[Stmt]) -> String {
    stmts.iter().map(|s| s.to_string()).collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem_names() {
        assert_eq!(mem_bits("mem16"), Some(16));
        assert_eq!(mem_bits("mem"), None);
        assert_eq!(mem_bits("memo"), None);
    }

    #[test]
    fn prints_as_s_expressions() {
        let n = |s: &str| Box::new(Expr::Name(s.into(), 0));
        let e = Expr::Cond(n("c"), Box::new(Expr::Binary(BinOp::ShrS, n("a"), n("b"))), Box::new(Expr::Int(0, 0)));
        assert_eq!(e.to_string(), "(? c (>>s a b) 0)");
    }
}
