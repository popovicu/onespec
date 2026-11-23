//! The operators every OneSpec language shares, and how tightly they bind.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

impl UnOp {
    pub fn spelling(self) -> &'static str {
        match self {
            UnOp::Neg => "-",
            UnOp::Not => "~",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    And,
    Or,
    Xor,
    Shl,
    ShrU,
    ShrS,
    Eq,
    Ne,
    LtS,
    LtU,
    LeS,
    LeU,
    GtS,
    GtU,
    GeS,
    GeU,
}

/// Every binary operator with its spelling and precedence (higher binds
/// tighter). Comparisons bind loosest, so `a & 1 == 0` means `(a & 1) == 0`.
pub const BINARY_OPS: &[(BinOp, &str, u8)] = &[
    (BinOp::Eq, "==", 1),
    (BinOp::Ne, "!=", 1),
    (BinOp::LtS, "<s", 1),
    (BinOp::LtU, "<u", 1),
    (BinOp::LeS, "<=s", 1),
    (BinOp::LeU, "<=u", 1),
    (BinOp::GtS, ">s", 1),
    (BinOp::GtU, ">u", 1),
    (BinOp::GeS, ">=s", 1),
    (BinOp::GeU, ">=u", 1),
    (BinOp::Or, "|", 2),
    (BinOp::Xor, "^", 3),
    (BinOp::And, "&", 4),
    (BinOp::Shl, "<<", 5),
    (BinOp::ShrU, ">>u", 5),
    (BinOp::ShrS, ">>s", 5),
    (BinOp::Add, "+", 6),
    (BinOp::Sub, "-", 6),
];

impl BinOp {
    pub fn spelling(self) -> &'static str {
        BINARY_OPS.iter().find(|(op, _, _)| *op == self).unwrap().1
    }
}
