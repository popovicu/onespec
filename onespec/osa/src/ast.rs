//! The parsed form of an OSA program. Positions are byte offsets into the
//! source, kept where a later check may need to point at something.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
pub use onespec_expr::ops::{BinOp, UnOp};

/// What a pointer or an array holds: words, or unsigned values of `N` bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elem {
    Word,
    U(u32),
}

/// The type of a variable or parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    /// A plain value: one word.
    Word,
    /// `*elem`: a word that points at `elem`s.
    Ptr(Elem),
    /// `elem[count]`: `count` `elem`s on the stack; the name is their address.
    Array(Elem, u64),
}

/// A whole program: its global variables and its functions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Program {
    pub globals: Vec<Global>,
    pub funcs: Vec<Func>,
}

/// `var name: ty = init;` outside any function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Global {
    pub name: String,
    pub pos: usize,
    pub ty: Ty,
    pub init: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Func {
    pub name: String,
    pub pos: usize,
    /// Whether it is `interrupt fn`: what runs when the program is interrupted.
    pub interrupt: bool,
    /// Each parameter's name, position, and type (`Word` or `Ptr`).
    pub params: Vec<(String, usize, Ty)>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    /// `var name: ty = init;`
    Var {
        name: String,
        pos: usize,
        ty: Ty,
        init: Option<Expr>,
    },
    /// `target = value;`, where `target` is a name, `*p`, or `p[i]`.
    Assign {
        target: Expr,
        value: Expr,
    },
    /// `if cond { then } else { els }`; `els` is empty without `else`.
    If {
        cond: Expr,
        then: Vec<Stmt>,
        els: Vec<Stmt>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    Break(usize),
    Return(Option<Expr>, usize),
    /// A call, for what it does.
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Int(u64, usize),
    /// `"text"`: the address of its bytes, followed by a 0.
    Str(Vec<u8>, usize),
    Name(String, usize),
    /// `name(args)`
    Call {
        name: String,
        pos: usize,
        args: Vec<Expr>,
    },
    /// `*p`
    Deref(Box<Expr>, usize),
    /// `&name`
    AddrOf(String, usize),
    /// `base[index]`: the same as `*(base + index)`.
    Index(Box<Expr>, Box<Expr>, usize),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
}

impl fmt::Display for Elem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Elem::Word => write!(f, "word"),
            Elem::U(bits) => write!(f, "u{bits}"),
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Ty::Word => write!(f, "word"),
            Ty::Ptr(e) => write!(f, "*{e}"),
            Ty::Array(e, n) => write!(f, "{e}[{n}]"),
        }
    }
}

/// Prints expressions as S-expressions, e.g. `(+ (* p) 1)`.
impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Expr::Int(n, _) => write!(f, "{n}"),
            Expr::Str(s, _) => write!(f, "{:?}", alloc::string::String::from_utf8_lossy(s)),
            Expr::Name(n, _) => write!(f, "{n}"),
            Expr::Call { name, args, .. } => {
                write!(f, "({name}")?;
                args.iter().try_for_each(|a| write!(f, " {a}"))?;
                write!(f, ")")
            }
            Expr::Deref(p, _) => write!(f, "(* {p})"),
            Expr::AddrOf(n, _) => write!(f, "(& {n})"),
            Expr::Index(b, i, _) => write!(f, "{b}[{i}]"),
            Expr::Unary(op, x) => write!(f, "({} {x})", op.spelling()),
            Expr::Binary(op, a, b) => write!(f, "({} {a} {b})", op.spelling()),
            Expr::Cond(c, a, b) => write!(f, "(? {c} {a} {b})"),
        }
    }
}

/// Prints statements on one line, blocks in braces.
impl fmt::Display for Stmt {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Stmt::Var { name, ty, init: None, .. } => write!(f, "var {name}: {ty};"),
            Stmt::Var { name, ty, init: Some(e), .. } => write!(f, "var {name}: {ty} = {e};"),
            Stmt::Assign { target, value } => write!(f, "{target} = {value};"),
            Stmt::If { cond, then, els } if els.is_empty() => write!(f, "if {cond} {}", Block(then)),
            Stmt::If { cond, then, els } => write!(f, "if {cond} {} else {}", Block(then), Block(els)),
            Stmt::While { cond, body } => write!(f, "while {cond} {}", Block(body)),
            Stmt::Break(_) => write!(f, "break;"),
            Stmt::Return(None, _) => write!(f, "return;"),
            Stmt::Return(Some(e), _) => write!(f, "return {e};"),
            Stmt::Expr(e) => write!(f, "{e};"),
        }
    }
}

impl fmt::Display for Global {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.init {
            None => write!(f, "var {}: {};", self.name, self.ty),
            Some(e) => write!(f, "var {}: {} = {e};", self.name, self.ty),
        }
    }
}

impl fmt::Display for Func {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}fn {}(", if self.interrupt { "interrupt " } else { "" }, self.name)?;
        for (i, (name, _, ty)) in self.params.iter().enumerate() {
            write!(f, "{}{name}: {ty}", if i == 0 { "" } else { ", " })?;
        }
        write!(f, ") {}", Block(&self.body))
    }
}

/// Statements in braces: `{ a; b; }`.
pub struct Block<'a>(pub &'a [Stmt]);

impl fmt::Display for Block<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{{")?;
        self.0.iter().try_for_each(|s| write!(f, " {s}"))?;
        write!(f, " }}")
    }
}
