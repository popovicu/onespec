//! Rewrites a function's operations into others that do the same in fewer
//! steps: what can be worked out before the program runs, and what code
//! generation does better in another order. Code generation starts from
//! the result; the interpreter runs the original.

use crate::interp::Machine;
use crate::ir::Op;
use alloc::vec;
use alloc::vec::Vec;

/// `body`, rewritten for words of `m.word_bits`.
pub fn optimize(body: &[Op], m: &Machine) -> Vec<Op> {
    let mut out = Vec::new();
    for op in body {
        out.push(op.clone());
        while let Some((n, with)) = rewrite(&out, m) {
            out.truncate(out.len() - n);
            out.extend(with);
        }
    }
    out
}

/// How many operations at the end of `ops` to replace, and with what.
fn rewrite(ops: &[Op], m: &Machine) -> Option<(usize, Vec<Op>)> {
    use Op::*;
    let binary = |op: &Op| matches!(op, Add | Sub | And | Or | Xor | Shl | ShrU | ShrS | Eq | LtS | LtU);
    // The least and the greatest word, as `op` compares them.
    let top: u64 = 1 << (m.word_bits - 1);
    let least = |op: &Op| if *op == LtS { top } else { 0 };
    let greatest = |op: &Op| m.mask(least(op).wrapping_sub(1));
    Some(match ops {
        [.., Const(a), Const(b), op] if binary(op) => (3, vec![Const(m.binary(op, *a, *b))]),
        [.., Const(0), Add | Sub | Or | Xor | Shl | ShrU | ShrS] => (2, vec![]),
        [.., Const(0), JumpIfZero(l)] => (2, vec![Jump(*l)]),
        [.., Const(_), JumpIfZero(_)] => (2, vec![]),
        [.., Const(a), Const(b), Swap] => (3, vec![Const(*b), Const(*a)]),
        // x != 0 is 0 <u x, and a != b is a - b != 0; as a condition, x.
        [.., Const(0), Eq, Const(1), Xor] => (4, vec![Const(0), Swap, LtU]),
        [.., Eq, Const(1), Xor] => (3, vec![Sub, Const(0), Swap, LtU]),
        [.., Const(0), Swap, LtU, JumpIfZero(l)] => (4, vec![JumpIfZero(*l)]),
        // x >= k is k - 1 < x; x <= k is x < k + 1.
        [.., Const(k), op @ (LtS | LtU), Const(1), Xor] if *k != least(op) => {
            (4, vec![Const(m.mask(k.wrapping_sub(1))), Swap, op.clone()])
        }
        [.., Const(k), Swap, op @ (LtS | LtU), Const(1), Xor] if *k != greatest(op) => {
            (5, vec![Const(m.mask(k + 1)), op.clone()])
        }
        // A constant address stored to goes after the value, so that the
        // value is computed with nothing waiting below it.
        [.., Swap, Store(_)] => return None,
        [.., Store(e)] => {
            let at = value(&ops[..ops.len() - 1])?.checked_sub(1)?;
            if !matches!(ops[at], Const(_) | Frame(_) | Global(_)) {
                return None;
            }
            let value = ops[at + 1..ops.len() - 1].iter().cloned();
            (ops.len() - at, value.chain([ops[at].clone(), Swap, Store(*e)]).collect())
        }
        _ => return None,
    })
}

/// Where the operations that push the value on top of the stack start,
/// at the end of `ops`, if they do not jump.
fn value(ops: &[Op]) -> Option<usize> {
    use Op::*;
    let mut need = 1;
    for (i, op) in ops.iter().enumerate().rev() {
        let (pops, pushes) = match op {
            Const(_) | Frame(_) | Global(_) => (0, 1),
            Load(_) => (1, 1),
            Store(_) => (2, 0),
            Swap => (2, 2),
            Drop => (1, 0),
            Call(_, n) => (*n, 1),
            Label(_) | Jump(_) | JumpIfZero(_) | Return => return None,
            _ => (2, 1),
        };
        need = need + pops - pushes;
        if need == 0 {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Elem;
    use crate::ir::{Function, Program};
    use Op::*;
    use alloc::collections::BTreeMap;
    use alloc::format;

    fn machine() -> Machine {
        Machine { word_bits: 16, big_endian: false, stack_top: 0x8000, max_steps: 10_000 }
    }

    #[test]
    fn rewrites() {
        let x = || [Frame(0), Load(Elem::Word)];
        let opt = |ops: &[Op]| optimize(&[&x()[..], ops].concat(), &machine())[2..].to_vec();
        assert_eq!(optimize(&[Const(0), Const(1), Sub, Const(1), ShrU, Return], &machine()), [Const(0x7FFF), Return]);
        assert_eq!(opt(&[Const(0), Eq, Const(1), Xor, JumpIfZero(3)]), [JumpIfZero(3)]);
        assert_eq!(opt(&[Const(5), Eq, Const(1), Xor, JumpIfZero(3)]), [Const(5), Sub, JumpIfZero(3)]);
        assert_eq!(opt(&[Const(5), Eq, Const(1), Xor]), [Const(5), Sub, Const(0), Swap, LtU]);
        assert_eq!(opt(&[Const(5), LtU, Const(1), Xor]), [Const(4), Swap, LtU]);
        assert_eq!(opt(&[Const(0), LtU, Const(1), Xor]), [Const(0), LtU, Const(1), Xor]);
        assert_eq!(opt(&[Const(0x8000), LtS, Const(1), Xor]), [Const(0x8000), LtS, Const(1), Xor]);
        assert_eq!(opt(&[Const(5), Swap, LtS, Const(1), Xor]), [Const(6), LtS]);
        assert_eq!(opt(&[Const(0x7FFF), Swap, LtS, Const(1), Xor]), [Const(0x7FFF), Swap, LtS, Const(1), Xor]);
        let store = [Frame(2), Frame(0), Load(Elem::Word), Const(1), Call("f".into(), 2), Store(Elem::Word)];
        assert_eq!(optimize(&store, &machine()), [&store[1..5], &[Frame(2), Swap, Store(Elem::Word)]].concat());
        let store = [Frame(0), Load(Elem::Word), Const(1), Store(Elem::U(8))];
        assert_eq!(optimize(&store, &machine()), store);
        assert_eq!(
            optimize(&[Label(1), Const(1), JumpIfZero(2), Const(0), JumpIfZero(1)], &machine()),
            [Label(1), Jump(1)]
        );
    }

    /// Each comparison, at the edges, gives what it gave before.
    #[test]
    fn same_answers() {
        let m = machine();
        for op in ["<u", "<s", ">u", ">s", "<=u", "<=s", ">=u", ">=s", "==", "!="] {
            for k in [0, 1, 0x7FFE, 0x7FFF, 0x8000, 0x8001, 0xFFFE, 0xFFFF] {
                for x in [0, 1, 0x7FFF, 0x8000, 0xFFFF] {
                    let src = format!(
                        "fn main() {{ var x = {x}; var r = x {op} {k}; while x {op} {k} {{ return r + 2; }} return r; }}"
                    );
                    let mut program: Program = crate::compile(&src, &BTreeMap::new(), 16).unwrap();
                    let before = m.run_program(&program, 0, &mut BTreeMap::new());
                    let main: &mut Function = &mut program.functions[0];
                    main.body = optimize(&main.body, &m);
                    assert_eq!(m.run_program(&program, 0, &mut BTreeMap::new()), before, "{src}");
                    assert!(before.is_ok());
                }
            }
        }
    }
}
