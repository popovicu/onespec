//! Which operands may be written as labels in assembly, read off the
//! semantics: an operand that a `pc` assignment adds to `pc` is relative,
//! one that is assigned to `pc` directly is absolute.

use super::ast::{BinOp, Expr, Place, Stmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label {
    /// Whether the operand is an offset from the instruction's own address.
    pub relative: bool,
    /// The operand is shifted left this much before use.
    pub shift: u32,
}

/// How a label for operand `field` is encoded, if `body` jumps by it.
pub fn label(body: &[Stmt], field: &str) -> Option<Label> {
    body.iter().find_map(|s| match s {
        Stmt::Assign { place: Place::Name(pc, _), value } if pc == "pc" => target(value, field),
        Stmt::If { then, els, .. } => label(then, field).or_else(|| label(els, field)),
        _ => None,
    })
}

/// `pc + x` or `x + pc` is relative; `x` alone is absolute.
fn target(e: &Expr, field: &str) -> Option<Label> {
    if let Expr::Binary(BinOp::Add, a, b) = e {
        let other = match (&**a, &**b) {
            (Expr::Name(n, _), x) | (x, Expr::Name(n, _)) if n == "pc" => x,
            _ => return None,
        };
        return scaled(other, field).map(|shift| Label { relative: true, shift });
    }
    scaled(e, field).map(|shift| Label { relative: false, shift })
}

/// `field` is shift 0; `field << k` is shift k.
fn scaled(e: &Expr, field: &str) -> Option<u32> {
    match e {
        Expr::Name(n, _) if n == field => Some(0),
        Expr::Binary(BinOp::Shl, a, b) => match (&**a, &**b) {
            (Expr::Name(n, _), Expr::Int(k, _)) if n == field && *k < 64 => Some(*k as u32),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sem::parse::parse;

    fn l(src: &str, field: &str) -> Option<Label> {
        label(&parse(src).unwrap(), field)
    }

    #[test]
    fn relative_branches() {
        let want = Some(Label { relative: true, shift: 1 });
        assert_eq!(l("if a == 0 { pc <- pc + (off << 1) } else { pc <- pc + 2 }", "off"), want);
        assert_eq!(l("rd <- pc + 2; pc <- pc + (off << 1)", "off"), want);
        assert_eq!(l("pc <- off + pc", "off"), Some(Label { relative: true, shift: 0 }));
    }

    #[test]
    fn absolute_jumps() {
        assert_eq!(l("pc <- target", "target"), Some(Label { relative: false, shift: 0 }));
        assert_eq!(l("pc <- target << 2", "target"), Some(Label { relative: false, shift: 2 }));
    }

    #[test]
    fn other_uses_are_not_labels() {
        assert_eq!(l("rd <- rs1 + imm; pc <- pc + 2", "imm"), None);
        assert_eq!(l("pc <- rs1 + imm", "imm"), None);
        assert_eq!(l("pc <- pc + (off << 1) + 2", "off"), None);
        assert_eq!(l("pc <- pc + (off << 64)", "off"), None);
    }
}
