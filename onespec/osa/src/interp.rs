//! Runs the intermediate form directly, with no ISA: the reference for what
//! an OSA program does. Words are `word_bits` wide; memory is bytes,
//! reached through `Memory`, holding words in `endian` order. Frames grow
//! down from `stack_top`.

use crate::ast::Elem;
use crate::ir::{Datum, Function, Op, Program};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Byte-wide memory, as the program sees it.
pub trait Memory {
    fn read(&mut self, addr: u64) -> u8;
    fn write(&mut self, addr: u64, value: u8);
}

impl Memory for BTreeMap<u64, u8> {
    fn read(&mut self, addr: u64) -> u8 {
        self.get(&addr).copied().unwrap_or(0)
    }
    fn write(&mut self, addr: u64, value: u8) {
        self.insert(addr, value);
    }
}

pub struct Machine {
    pub word_bits: u32,
    pub big_endian: bool,
    pub stack_top: u64,
    /// Operations after which a run gives up.
    pub max_steps: u64,
}

/// A function being run: which, where in it, its frame, and its stack.
struct Activation<'a> {
    f: &'a Function,
    labels: BTreeMap<u32, usize>,
    pc: usize,
    frame: u64,
    stack: Vec<u64>,
}

impl Machine {
    /// `v`, cut to a word.
    pub fn mask(&self, v: u64) -> u64 {
        if self.word_bits == 64 { v } else { v & ((1 << self.word_bits) - 1) }
    }

    fn signed(&self, v: u64) -> i64 {
        let unused = 64 - self.word_bits;
        ((v << unused) as i64) >> unused
    }

    fn bytes(&self, e: Elem) -> u64 {
        match e {
            Elem::Word => self.word_bits as u64 / 8,
            Elem::U(bits) => bits as u64 / 8,
        }
    }

    /// The byte addresses of an `e` at `addr`, most significant first.
    fn span(&self, e: Elem, addr: u64) -> Vec<u64> {
        let n = self.bytes(e);
        let at = |i: u64| self.mask(addr.wrapping_add(i));
        if self.big_endian { (0..n).map(at).collect() } else { (0..n).rev().map(at).collect() }
    }

    /// What the binary operation `op` gives for `a` and `b`.
    pub fn binary(&self, op: &Op, a: u64, b: u64) -> u64 {
        let bits = self.word_bits as u64;
        self.mask(match op {
            Op::Add => a.wrapping_add(b),
            Op::Sub => a.wrapping_sub(b),
            Op::And => a & b,
            Op::Or => a | b,
            Op::Xor => a ^ b,
            Op::Shl if b >= bits => 0,
            Op::Shl => a << b,
            Op::ShrU if b >= bits => 0,
            Op::ShrU => a >> b,
            Op::ShrS => (self.signed(a) >> b.min(bits - 1)) as u64,
            Op::Eq => (a == b) as u64,
            Op::LtS => (self.signed(a) < self.signed(b)) as u64,
            Op::LtU => (a < b) as u64,
            _ => unreachable!("not a binary operation: {op:?}"),
        })
    }

    /// Runs `program`'s `main`, its globals laid out from `data`, and
    /// returns what `main` returns.
    pub fn run_program(&self, program: &Program, data: u64, mem: &mut dyn Memory) -> Result<u64, String> {
        // Each global starts on a word boundary.
        let (mut at, wb) = (data, self.bytes(Elem::Word));
        let mut addresses = BTreeMap::new();
        for g in &program.globals {
            addresses.insert(g.name.clone(), at);
            let size: u64 = g.data.iter().map(|d| self.size(d)).sum();
            at += size.div_ceil(wb) * wb;
        }
        for g in &program.globals {
            let mut at = addresses[&g.name];
            for d in &g.data {
                match d {
                    Datum::Word(v) => self.store(Elem::Word, at, *v, mem),
                    Datum::Address(name) => self.store(Elem::Word, at, addresses[name], mem),
                    Datum::Bytes(bytes) => bytes.iter().enumerate().for_each(|(i, b)| mem.write(at + i as u64, *b)),
                    Datum::Zero(n) => (0..*n).for_each(|i| mem.write(at + i, 0)),
                }
                at += self.size(d);
            }
        }
        self.run_with(&program.functions, &addresses, "main", &[], mem)
    }

    fn size(&self, d: &Datum) -> u64 {
        match d {
            Datum::Word(_) | Datum::Address(_) => self.bytes(Elem::Word),
            Datum::Bytes(b) => b.len() as u64,
            Datum::Zero(n) => *n,
        }
    }

    /// Runs `entry` with `args`, and returns what it returns.
    pub fn run(&self, program: &[Function], entry: &str, args: &[u64], mem: &mut dyn Memory) -> Result<u64, String> {
        self.run_with(program, &BTreeMap::new(), entry, args, mem)
    }

    fn run_with(
        &self,
        program: &[Function],
        globals: &BTreeMap<String, u64>,
        entry: &str,
        args: &[u64],
        mem: &mut dyn Memory,
    ) -> Result<u64, String> {
        let find = |name: &str| program.iter().find(|f| f.name == name).ok_or(format!("no function {name}"));
        let mut calls: Vec<Activation> = Vec::new();
        let (mut sp, mut steps) = (self.stack_top, 0);
        self.enter(&mut calls, &mut sp, find(entry)?, args, mem);
        loop {
            steps += 1;
            if steps > self.max_steps {
                return Err(format!("gave up after {} steps", self.max_steps));
            }
            let a = calls.last_mut().unwrap();
            let Some(op) = a.f.body.get(a.pc) else {
                return Err(format!("{} ran off its end", a.f.name));
            };
            a.pc += 1;
            let pop = |a: &mut Activation| a.stack.pop().ok_or(format!("{}: the stack is empty", a.f.name));
            match op {
                Op::Const(k) => a.stack.push(self.mask(*k)),
                Op::Global(name) => a.stack.push(*globals.get(name).ok_or(format!("no global {name}"))?),
                Op::Frame(off) => a.stack.push(self.mask(a.frame.wrapping_add(*off))),
                Op::Load(e) => {
                    let addr = pop(a)?;
                    let v = self.span(*e, addr).into_iter().fold(0, |v, at| (v << 8) | mem.read(at) as u64);
                    a.stack.push(v);
                }
                Op::Store(e) => {
                    let (v, addr) = (pop(a)?, pop(a)?);
                    self.store(*e, addr, v, mem);
                }
                Op::Swap => {
                    let (b, x) = (pop(a)?, pop(a)?);
                    a.stack.extend([b, x]);
                }
                Op::Drop => drop(pop(a)?),
                Op::Label(_) => {}
                Op::Jump(l) => a.pc = a.labels[l],
                Op::JumpIfZero(l) => {
                    if pop(a)? == 0 {
                        a.pc = a.labels[l];
                    }
                }
                Op::Call(name, n) => {
                    let at = a.stack.len().checked_sub(*n).ok_or(format!("{}: the stack is empty", a.f.name))?;
                    let args: Vec<u64> = a.stack.split_off(at);
                    self.enter(&mut calls, &mut sp, find(name)?, &args, mem);
                }
                Op::Return => {
                    let v = pop(a)?;
                    let done = calls.pop().unwrap();
                    sp = self.mask(done.frame.wrapping_add(done.f.frame));
                    match calls.last_mut() {
                        Some(caller) => caller.stack.push(v),
                        None => return Ok(v),
                    }
                }
                _ => {
                    let (b, x) = (pop(a)?, pop(a)?);
                    a.stack.push(self.binary(op, x, b));
                }
            }
        }
    }

    /// Starts `f`: a frame below `sp`, holding `args` in its first words.
    fn enter<'p>(
        &self,
        calls: &mut Vec<Activation<'p>>,
        sp: &mut u64,
        f: &'p Function,
        args: &[u64],
        mem: &mut dyn Memory,
    ) {
        *sp = self.mask(sp.wrapping_sub(f.frame));
        let labels = f.body.iter().enumerate().filter_map(|(i, op)| match op {
            Op::Label(l) => Some((*l, i)),
            _ => None,
        });
        for (i, &v) in args.iter().enumerate() {
            self.store(Elem::Word, sp.wrapping_add(i as u64 * self.bytes(Elem::Word)), v, mem);
        }
        calls.push(Activation { f, labels: labels.collect(), pc: 0, frame: *sp, stack: Vec::new() });
    }

    fn store(&self, e: Elem, addr: u64, v: u64, mem: &mut dyn Memory) {
        let span = self.span(e, addr);
        for (i, at) in span.iter().rev().enumerate() {
            mem.write(*at, (v >> (8 * i)) as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Op::*;
    use alloc::string::ToString;
    use alloc::vec;

    fn machine(word_bits: u32, big_endian: bool) -> Machine {
        Machine { word_bits, big_endian, stack_top: 0x1000, max_steps: 1000 }
    }

    fn func(name: &str, params: usize, frame: u64, body: Vec<Op>) -> Function {
        Function { name: name.to_string(), params, frame, body }
    }

    /// Runs `body` as `main` on 16-bit little-endian words.
    fn run(body: Vec<Op>) -> Result<u64, String> {
        machine(16, false).run(&[func("main", 0, 4, body)], "main", &[], &mut BTreeMap::new())
    }

    #[test]
    fn arithmetic_wraps_and_signedness_is_explicit() {
        assert_eq!(run(vec![Const(0xFFFF), Const(2), Add, Return]), Ok(1));
        assert_eq!(run(vec![Const(1), Const(2), Sub, Return]), Ok(0xFFFF));
        assert_eq!(run(vec![Const(0xFFFF), Const(1), LtS, Return]), Ok(1));
        assert_eq!(run(vec![Const(0xFFFF), Const(1), LtU, Return]), Ok(0));
        assert_eq!(run(vec![Const(0x8000), Const(15), ShrS, Return]), Ok(0xFFFF));
        assert_eq!(run(vec![Const(0x8000), Const(16), ShrU, Return]), Ok(0));
        assert_eq!(run(vec![Const(1), Const(16), Shl, Return]), Ok(0));
        assert_eq!(run(vec![Const(3), Const(5), Swap, Sub, Return]), Ok(2));
    }

    #[test]
    fn loops_with_labels() {
        // Sums 1..=10 in frame words 0 (sum) and 1 (counter).
        #[rustfmt::skip]
        let body = vec![
            Frame(2), Const(10), Store(Elem::Word),
            Label(0),
            Frame(2), Load(Elem::Word), JumpIfZero(1),
            Frame(0), Frame(0), Load(Elem::Word), Frame(2), Load(Elem::Word), Add, Store(Elem::Word),
            Frame(2), Frame(2), Load(Elem::Word), Const(1), Sub, Store(Elem::Word),
            Jump(0),
            Label(1),
            Frame(0), Load(Elem::Word), Return,
        ];
        assert_eq!(run(body), Ok(55));
    }

    #[test]
    fn memory_in_byte_order() {
        let store = vec![Const(0x100), Const(0x1234), Store(Elem::Word), Const(0x101), Load(Elem::U(8)), Return];
        assert_eq!(run(store.clone()), Ok(0x12), "little-endian: the high byte second");
        let program = [func("main", 0, 0, store)];
        assert_eq!(machine(16, true).run(&program, "main", &[], &mut BTreeMap::new()), Ok(0x34));
        let mut mem = BTreeMap::new();
        let body = vec![Const(0x10), Const(0xABCD), Store(Elem::U(8)), Const(0), Return];
        machine(16, false).run(&[func("main", 0, 0, body)], "main", &[], &mut mem).unwrap();
        assert_eq!(mem, BTreeMap::from([(0x10, 0xCD)]), "a byte store keeps the low byte");
    }

    #[test]
    fn calls_pass_arguments_in_the_frame() {
        let program = [
            func("main", 0, 0, vec![Const(7), Const(2), Call("sub".into(), 2), Return]),
            func("sub", 2, 4, vec![Frame(0), Load(Elem::Word), Frame(2), Load(Elem::Word), Sub, Return]),
        ];
        assert_eq!(machine(16, false).run(&program, "main", &[], &mut BTreeMap::new()), Ok(5));
    }

    #[test]
    fn globals_are_laid_out_from_data() {
        use crate::ir::{Datum, Global};
        let global = |name: &str, data| Global { name: name.to_string(), data };
        let program = Program {
            functions: vec![func("main", 0, 0, vec![Global("p".into()), Load(Elem::Word), Load(Elem::U(8)), Return])],
            globals: vec![
                global("n", vec![Datum::Word(5), Datum::Zero(1)]),
                global("p", vec![Datum::Address("0".into())]),
                global("0", vec![Datum::Bytes(b"hi".to_vec())]),
            ],
            interrupt: None,
        };
        let mut mem = BTreeMap::new();
        assert_eq!(machine(16, false).run_program(&program, 0x10, &mut mem), Ok('h' as u64));
        // n takes two words, its zero byte padded; p points at the string.
        assert_eq!(
            mem,
            BTreeMap::from([(0x10, 5), (0x11, 0), (0x12, 0), (0x14, 0x16), (0x15, 0), (0x16, b'h'), (0x17, b'i')])
        );
    }

    #[test]
    fn failures() {
        assert_eq!(run(vec![Label(0), Jump(0)]), Err("gave up after 1000 steps".into()));
        assert_eq!(run(vec![Const(1)]), Err("main ran off its end".into()));
        assert_eq!(run(vec![Add]), Err("main: the stack is empty".into()));
        assert_eq!(run(vec![Call("f".into(), 0)]), Err("no function f".into()));
    }
}
