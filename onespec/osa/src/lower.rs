//! Checks a parsed program and lowers it to the intermediate form.
//!
//! Every local lives in its function's frame, one word each, parameters
//! first. A name is visible from its declaration to the end of its
//! function. Other names are globals, visible everywhere, or symbols (a
//! system's device addresses), which are constants. A string is a global
//! holding its bytes and a 0.

use crate::ast::{BinOp, Elem, Expr, Func, Program, Stmt, Ty, UnOp};
use crate::ir::{self, Datum, Function, Op};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use onespec_expr::Error;

/// Lowers `program` for words of `word_bits` bits; `symbols` are
/// constants the program may name, cut to the word as the program uses
/// them.
pub fn lower(program: &Program, symbols: &BTreeMap<String, u64>, word_bits: u32) -> Result<ir::Program, Error> {
    let ones = if word_bits == 64 { u64::MAX } else { (1 << word_bits) - 1 };
    let symbols: &BTreeMap<_, _> = &symbols.iter().map(|(name, v)| (name.clone(), v & ones)).collect();
    let funcs = &program.funcs;
    for (i, f) in funcs.iter().enumerate() {
        if funcs[..i].iter().any(|g| g.name == f.name) {
            return Err(Error::at(f.pos, format!("function {} is defined twice", f.name)));
        }
    }
    let mut interrupts = funcs.iter().filter(|f| f.interrupt);
    let interrupt = interrupts.next();
    if let Some(f) = interrupts.next() {
        return Err(Error::at(f.pos, "a program has at most one interrupt function"));
    }
    if let Some(f) = interrupt.filter(|f| !f.params.is_empty()) {
        return Err(Error::at(f.pos, format!("interrupt function {} takes no parameters", f.name)));
    }
    let (mut types, mut strings, mut globals) = (BTreeMap::new(), Vec::new(), Vec::new());
    for g in &program.globals {
        if types.insert(g.name.clone(), g.ty).is_some() {
            return Err(Error::at(g.pos, format!("global {} is defined twice", g.name)));
        }
        let size = |e| elem_bytes(e, word_bits, g.pos);
        let fits = |n: u64, pos| match word_bits < 64 && n >> word_bits != 0 {
            true => Err(Error::at(pos, format!("{n} does not fit in a {word_bits}-bit word"))),
            false => Ok(Datum::Word(n)),
        };
        let datum = match (g.ty, &g.init) {
            (Ty::Array(_, 0), _) => return Err(Error::at(g.pos, "an array needs at least one element")),
            (Ty::Array(..), Some(_)) => return Err(Error::at(g.pos, "an array cannot have an initial value")),
            (Ty::Array(e, n), None) => Datum::Zero(n.saturating_mul(size(e)?)),
            (Ty::Ptr(e), _) if size(e).is_err() => return Err(size(e).unwrap_err()),
            (_, None) => Datum::Word(0),
            (_, Some(Expr::Int(n, pos))) => fits(*n, *pos)?,
            (_, Some(Expr::Unary(UnOp::Neg, x))) if matches!(**x, Expr::Int(..)) => {
                let Expr::Int(n, pos) = **x else { unreachable!() };
                fits(n, pos)?;
                Datum::Word(if word_bits == 64 { n.wrapping_neg() } else { n.wrapping_neg() & ((1 << word_bits) - 1) })
            }
            (_, Some(Expr::Name(name, _))) if symbols.contains_key(name) => Datum::Word(symbols[name]),
            (_, Some(Expr::Str(bytes, _))) => {
                strings.push(bytes.clone());
                Datum::Address((strings.len() - 1).to_string())
            }
            (_, Some(e)) => return Err(Error::at(pos(e), "a global starts as a number, a symbol, or a string")),
        };
        globals.push(ir::Global { name: g.name.clone(), data: alloc::vec![datum] });
    }
    let functions = funcs
        .iter()
        .map(|f| Lower::new(funcs, symbols, word_bits, &types, &mut strings).func(f))
        .collect::<Result<_, _>>()?;
    for (i, mut bytes) in strings.into_iter().enumerate() {
        bytes.push(0);
        globals.push(ir::Global { name: i.to_string(), data: alloc::vec![Datum::Bytes(bytes)] });
    }
    Ok(ir::Program { functions, globals, interrupt: interrupt.map(|f| f.name.clone()) })
}

/// The bytes of one `e`, if words of `word_bits` can hold it.
fn elem_bytes(e: Elem, word_bits: u32, pos: usize) -> Result<u64, Error> {
    match e {
        Elem::Word => Ok(word_bits as u64 / 8),
        Elem::U(bits) if bits <= word_bits => Ok(bits as u64 / 8),
        Elem::U(bits) => Err(Error::at(pos, format!("u{bits} is wider than a {word_bits}-bit word"))),
    }
}

/// What an expression's value is: a word, or a pointer to `Elem`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Val {
    Word,
    Ptr(Elem),
}

struct Local {
    name: String,
    offset: u64,
    ty: Ty,
}

/// Lowers one function.
struct Lower<'a> {
    funcs: &'a [Func],
    symbols: &'a BTreeMap<String, u64>,
    globals: &'a BTreeMap<String, Ty>,
    /// Every string so far, in every function.
    strings: &'a mut Vec<Vec<u8>>,
    word_bits: u32,
    locals: Vec<Local>,
    frame: u64,
    body: Vec<Op>,
    labels: u32,
    /// The label after each enclosing loop, innermost last.
    loops: Vec<u32>,
}

/// Where an expression starts, for errors.
fn pos(e: &Expr) -> usize {
    match e {
        Expr::Int(_, p)
        | Expr::Str(_, p)
        | Expr::Name(_, p)
        | Expr::Deref(_, p)
        | Expr::AddrOf(_, p)
        | Expr::Index(_, _, p) => *p,
        Expr::Call { pos, .. } => *pos,
        Expr::Unary(_, x) | Expr::Binary(_, x, _) | Expr::Cond(x, _, _) => pos(x),
    }
}

impl<'a> Lower<'a> {
    fn new(
        funcs: &'a [Func],
        symbols: &'a BTreeMap<String, u64>,
        word_bits: u32,
        globals: &'a BTreeMap<String, Ty>,
        strings: &'a mut Vec<Vec<u8>>,
    ) -> Lower<'a> {
        Lower {
            funcs,
            symbols,
            globals,
            strings,
            word_bits,
            locals: Vec::new(),
            frame: 0,
            body: Vec::new(),
            labels: 0,
            loops: Vec::new(),
        }
    }

    fn word_bytes(&self) -> u64 {
        self.word_bits as u64 / 8
    }

    fn func(mut self, f: &Func) -> Result<Function, Error> {
        for (name, pos, ty) in &f.params {
            self.declare(name, *pos, *ty)?;
        }
        self.block(&f.body)?;
        self.body.extend([Op::Const(0), Op::Return]);
        Ok(Function { name: f.name.clone(), params: f.params.len(), frame: self.frame, body: self.body })
    }

    fn declare(&mut self, name: &str, pos: usize, ty: Ty) -> Result<u64, Error> {
        if self.locals.iter().any(|l| l.name == name) {
            return Err(Error::at(pos, format!("{name} is already declared")));
        }
        let wb = self.word_bytes();
        let size = match ty {
            Ty::Word => wb,
            Ty::Ptr(e) => self.elem_bytes(e, pos).map(|_| wb)?,
            Ty::Array(_, 0) => return Err(Error::at(pos, "an array needs at least one element")),
            Ty::Array(e, n) => n.saturating_mul(self.elem_bytes(e, pos)?).div_ceil(wb).saturating_mul(wb),
        };
        let offset = self.frame;
        self.frame = self.frame.saturating_add(size);
        if self.word_bits < 64 && self.frame >> self.word_bits != 0 {
            return Err(Error::at(pos, "the function's locals do not fit in memory"));
        }
        self.locals.push(Local { name: name.into(), offset, ty });
        Ok(offset)
    }

    /// The bytes of one `e`, if the ISA's words can hold it.
    fn elem_bytes(&self, e: Elem, pos: usize) -> Result<u64, Error> {
        elem_bytes(e, self.word_bits, pos)
    }

    /// The variable `name`, local or global: the operation that pushes its
    /// address, and its type.
    fn variable(&self, name: &str) -> Option<(Op, Ty)> {
        match (self.local(name), self.globals.get(name)) {
            (Some(l), _) => Some((Op::Frame(l.offset), l.ty)),
            (None, Some(ty)) => Some((Op::Global(name.into()), *ty)),
            (None, None) => None,
        }
    }

    /// Multiplies the index on the stack by the size of an `e`.
    fn scale(&mut self, e: Elem) {
        let bytes = self.elem_bytes(e, 0).expect("element types are checked where declared");
        if bytes > 1 {
            self.body.extend([Op::Const(bytes.trailing_zeros() as u64), Op::Shl]);
        }
    }

    /// Pushes the address of `base[index]`, and returns what is there.
    fn element(&mut self, base: &Expr, index: &Expr, pos: usize) -> Result<Elem, Error> {
        let Val::Ptr(e) = self.expr(base)? else {
            return Err(Error::at(pos, "only a pointer or an array can be indexed"));
        };
        self.expr(index)?;
        self.scale(e);
        self.body.push(Op::Add);
        Ok(e)
    }

    /// Pushes the pointer `p`, and returns what it points at.
    fn pointer(&mut self, p: &Expr, pos: usize) -> Result<Elem, Error> {
        match self.expr(p)? {
            Val::Ptr(e) => Ok(e),
            Val::Word => {
                Err(Error::at(pos, "only a pointer can be dereferenced; declare it with a pointer type such as *u8"))
            }
        }
    }

    fn local(&self, name: &str) -> Option<&Local> {
        self.locals.iter().find(|l| l.name == name)
    }

    fn label(&mut self) -> u32 {
        self.labels += 1;
        self.labels
    }

    fn block(&mut self, stmts: &[Stmt]) -> Result<(), Error> {
        stmts.iter().try_for_each(|s| self.stmt(s))
    }

    fn stmt(&mut self, s: &Stmt) -> Result<(), Error> {
        match s {
            Stmt::Var { pos, ty: Ty::Array(..), init: Some(_), .. } => {
                return Err(Error::at(*pos, "an array cannot have an initial value"));
            }
            Stmt::Var { name, pos, ty, init } => {
                let offset = self.declare(name, *pos, *ty)?;
                if let Some(e) = init {
                    self.body.push(Op::Frame(offset));
                    self.expr(e)?;
                    self.body.push(Op::Store(Elem::Word));
                }
            }
            Stmt::Assign { target, value } => self.assign(target, value)?,
            Stmt::If { cond, then, els } => {
                let (otherwise, end) = (self.label(), self.label());
                self.expr(cond)?;
                self.body.push(Op::JumpIfZero(otherwise));
                self.block(then)?;
                self.body.extend([Op::Jump(end), Op::Label(otherwise)]);
                self.block(els)?;
                self.body.push(Op::Label(end));
            }
            Stmt::While { cond, body } => {
                let (top, end) = (self.label(), self.label());
                self.body.push(Op::Label(top));
                self.expr(cond)?;
                self.body.push(Op::JumpIfZero(end));
                self.loops.push(end);
                self.block(body)?;
                self.loops.pop();
                self.body.extend([Op::Jump(top), Op::Label(end)]);
            }
            Stmt::Break(pos) => {
                let end = *self.loops.last().ok_or(Error::at(*pos, "break outside a loop"))?;
                self.body.push(Op::Jump(end));
            }
            Stmt::Return(value, _) => {
                match value {
                    Some(e) => drop(self.expr(e)?),
                    None => self.body.push(Op::Const(0)),
                }
                self.body.push(Op::Return);
            }
            Stmt::Expr(e @ Expr::Call { .. }) => {
                self.expr(e)?;
                self.body.push(Op::Drop);
            }
            Stmt::Expr(e) => return Err(Error::at(pos(e), "this does nothing; only a call can stand alone")),
        }
        Ok(())
    }

    fn assign(&mut self, target: &Expr, value: &Expr) -> Result<(), Error> {
        let e = match target {
            Expr::Name(name, pos) => match self.variable(name) {
                Some((_, Ty::Array(..))) => return Err(Error::at(*pos, "an array cannot be assigned")),
                Some((address, _)) => {
                    self.body.push(address);
                    Elem::Word
                }
                None => return Err(Error::at(*pos, format!("{name} is not a variable"))),
            },
            Expr::Deref(p, pos) => self.pointer(p, *pos)?,
            Expr::Index(base, index, pos) => self.element(base, index, *pos)?,
            _ => return Err(Error::at(pos(target), "only a variable, *p, or p[i] can be assigned")),
        };
        self.expr(value)?;
        self.body.push(Op::Store(e));
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<Val, Error> {
        match e {
            Expr::Int(n, pos) => {
                if self.word_bits < 64 && *n >> self.word_bits != 0 {
                    return Err(Error::at(*pos, format!("{n} does not fit in a {}-bit word", self.word_bits)));
                }
                self.body.push(Op::Const(*n));
            }
            Expr::Name(name, pos) => match (self.variable(name), self.symbols.get(name)) {
                (Some((address, ty)), _) => {
                    self.body.push(address);
                    match ty {
                        // An array's name is its address.
                        Ty::Array(e, _) => return Ok(Val::Ptr(e)),
                        Ty::Ptr(e) => {
                            self.body.push(Op::Load(Elem::Word));
                            return Ok(Val::Ptr(e));
                        }
                        Ty::Word => self.body.push(Op::Load(Elem::Word)),
                    }
                }
                (None, Some(v)) => self.body.push(Op::Const(*v)),
                (None, None) => return Err(Error::at(*pos, format!("unknown name {name}"))),
            },
            Expr::Call { name, pos, args } => {
                let f = self.funcs.iter().find(|f| f.name == *name);
                let f = f.ok_or(Error::at(*pos, format!("unknown function {name}")))?;
                if f.params.len() != args.len() {
                    let msg = format!("{name} takes {} arguments, not {}", f.params.len(), args.len());
                    return Err(Error::at(*pos, msg));
                }
                for a in args {
                    self.expr(a)?;
                }
                self.body.push(Op::Call(name.clone(), args.len()));
            }
            Expr::Unary(op, x) => {
                self.expr(x)?;
                let ones = if self.word_bits == 64 { u64::MAX } else { (1 << self.word_bits) - 1 };
                match op {
                    UnOp::Neg => self.body.extend([Op::Const(0), Op::Swap, Op::Sub]),
                    UnOp::Not => self.body.extend([Op::Const(ones), Op::Xor]),
                }
            }
            Expr::Binary(op, a, b) => {
                let (va, vb) = (self.expr(a)?, self.expr(b)?);
                match (op, va, vb) {
                    // Pointer arithmetic counts in elements, as in C.
                    (BinOp::Add, Val::Ptr(e), Val::Word) | (BinOp::Sub, Val::Ptr(e), Val::Word) => {
                        self.scale(e);
                        self.binary(*op);
                        return Ok(Val::Ptr(e));
                    }
                    (BinOp::Sub, Val::Ptr(e), Val::Ptr(f)) if e == f => {
                        let bytes = self.elem_bytes(e, 0).expect("checked where declared");
                        self.body.extend([Op::Sub, Op::Const(bytes.trailing_zeros() as u64), Op::ShrS]);
                    }
                    (BinOp::Add, Val::Word, Val::Ptr(_)) => {
                        return Err(Error::at(pos(a), "write the pointer first: p + n"));
                    }
                    _ => self.binary(*op),
                }
            }
            Expr::Cond(c, a, b) => {
                let (otherwise, end) = (self.label(), self.label());
                self.expr(c)?;
                self.body.push(Op::JumpIfZero(otherwise));
                self.expr(a)?;
                self.body.extend([Op::Jump(end), Op::Label(otherwise)]);
                self.expr(b)?;
                self.body.push(Op::Label(end));
            }
            Expr::Deref(p, pos) => {
                let e = self.pointer(p, *pos)?;
                self.body.push(Op::Load(e));
            }
            Expr::Index(base, index, pos) => {
                let e = self.element(base, index, *pos)?;
                self.body.push(Op::Load(e));
            }
            Expr::Str(bytes, _) => {
                self.strings.push(bytes.clone());
                self.body.push(Op::Global((self.strings.len() - 1).to_string()));
                return Ok(Val::Ptr(Elem::U(8)));
            }
            Expr::AddrOf(name, pos) => {
                let (address, ty) = self.variable(name).ok_or(Error::at(*pos, "& needs a variable"))?;
                self.body.push(address);
                return Ok(Val::Ptr(match ty {
                    Ty::Array(e, _) => e,
                    _ => Elem::Word,
                }));
            }
        }
        Ok(Val::Word)
    }

    /// Applies `op` to the two values on the stack, from the operations
    /// the intermediate form has: `a > b` is `b < a`, `a <= b` is
    /// `(b < a) ^ 1`, and so on.
    fn binary(&mut self, op: BinOp) {
        use alloc::vec;
        let (ops, negate) = match op {
            BinOp::Add => (vec![Op::Add], false),
            BinOp::Sub => (vec![Op::Sub], false),
            BinOp::And => (vec![Op::And], false),
            BinOp::Or => (vec![Op::Or], false),
            BinOp::Xor => (vec![Op::Xor], false),
            BinOp::Shl => (vec![Op::Shl], false),
            BinOp::ShrU => (vec![Op::ShrU], false),
            BinOp::ShrS => (vec![Op::ShrS], false),
            BinOp::Eq => (vec![Op::Eq], false),
            BinOp::Ne => (vec![Op::Eq], true),
            BinOp::LtS => (vec![Op::LtS], false),
            BinOp::LtU => (vec![Op::LtU], false),
            BinOp::GtS => (vec![Op::Swap, Op::LtS], false),
            BinOp::GtU => (vec![Op::Swap, Op::LtU], false),
            BinOp::LeS => (vec![Op::Swap, Op::LtS], true),
            BinOp::LeU => (vec![Op::Swap, Op::LtU], true),
            BinOp::GeS => (vec![Op::LtS], true),
            BinOp::GeU => (vec![Op::LtU], true),
        };
        self.body.extend(ops);
        if negate {
            self.body.extend([Op::Const(1), Op::Xor]);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::interp::Machine;
    use alloc::collections::BTreeMap;
    use alloc::string::{String, ToString};

    #[test]
    fn one_interrupt_function_without_parameters() {
        let err = |src: &str| crate::compile(src, &BTreeMap::new(), 16).unwrap_err().msg;
        assert_eq!(
            err("interrupt fn a() {} interrupt fn b() {} fn main() {}"),
            "a program has at most one interrupt function"
        );
        assert_eq!(err("interrupt fn a(x) {} fn main() {}"), "interrupt function a takes no parameters");
        let program = crate::compile("interrupt fn a() {} fn main() {}", &BTreeMap::new(), 16).unwrap();
        assert_eq!(program.interrupt.as_deref(), Some("a"));
        // The interpreter runs main; nothing interrupts it.
        assert_eq!(run("var n = 4; interrupt fn a() { n = 9; } fn main() { return n; }"), Ok(4));
    }

    /// Compiles `src` for 16-bit little-endian words, with the symbol
    /// `OUT = 0x100`, and runs `main`.
    fn run(src: &str) -> Result<u64, String> {
        let symbols = BTreeMap::from([("OUT".to_string(), 0x100)]);
        let program = crate::compile(src, &symbols, 16).map_err(|e| e.msg)?;
        let machine = Machine { word_bits: 16, big_endian: false, stack_top: 0x8000, max_steps: 100_000 };
        machine.run_program(&program, 0x100, &mut BTreeMap::new())
    }

    #[test]
    fn arithmetic_and_comparisons() {
        assert_eq!(run("fn main() { return 2 + 3 - 1; }"), Ok(4));
        assert_eq!(run("fn main() { return -1; }"), Ok(0xFFFF));
        assert_eq!(run("fn main() { return ~0x00FF ^ OUT; }"), Ok(0xFE00));
        let compare = |op: &str| {
            let src = alloc::format!("fn main() {{ return (-1 {op} 1) | (1 {op} -1) << 1 | (1 {op} 1) << 2; }}");
            run(&src).unwrap()
        };
        // Bits: -1 op 1, 1 op -1, 1 op 1.
        assert_eq!([">s", "<s", ">=s", "<=s"].map(compare), [0b010, 0b001, 0b110, 0b101]);
        assert_eq!([">u", "<u", ">=u", "<=u"].map(compare), [0b001, 0b010, 0b101, 0b110]);
        assert_eq!(["==", "!="].map(compare), [0b100, 0b011]);
    }

    #[test]
    fn control_flow() {
        let sum =
            "fn main() { var s = 0; var i = 0; while 1 { i = i + 1; if i >u 10 { break; } s = s + i; } return s; }";
        assert_eq!(run(sum), Ok(55));
        assert_eq!(run("fn main() { var x = 3; return x == 3 ? 7 : 8; }"), Ok(7));
        assert_eq!(run("fn main() { if 0 { return 1; } else if 2 { return 2; } }"), Ok(2));
        assert_eq!(run("fn main() { }"), Ok(0));
    }

    #[test]
    fn calls_and_recursion() {
        let fib = "fn fib(n) { if n <u 2 { return n; } return fib(n - 1) + fib(n - 2); } fn main() { return fib(10); }";
        assert_eq!(run(fib), Ok(55));
        let order = "fn sub(a, b) { return a - b; } fn main() { var x = 0; x = sub(9, 2); f(); return x; } fn f() {}";
        assert_eq!(run(order), Ok(7));
    }

    #[test]
    fn pointers_and_arrays() {
        assert_eq!(run("fn main() { var x = 5; var p: *word = &x; *p = 7; return x; }"), Ok(7));
        assert_eq!(run("fn main() { var b: u8[3]; b[0] = 0x1FF; b[1] = 2; return b[0] + b[1]; }"), Ok(0x101));
        let walk = "fn main() { var w: word[3]; w[2] = 9; var p: *word = w; p = p + 2; return *p + (p - w); }";
        assert_eq!(run(walk), Ok(11));
        let len = "fn len(s: *u8) { var n = 0; while s[n] != 0 { n = n + 1; } return n; } \
                   fn main() { var b: u8[4]; b[0] = 'h'; b[1] = 'i'; b[2] = 0; return len(b); }";
        assert_eq!(run(len), Ok(2));
        assert_eq!(run("fn main() { var c: *u8 = OUT; *c = 0x141; return *c + c[1]; }"), Ok(0x41));
        assert_eq!(run("fn main() { var h: u16[2]; var p: *u16 = &h; p[1] = 3; return *(p + 1) << 1; }"), Ok(6));
    }

    #[test]
    fn globals_and_strings() {
        let counter = "var count = 3; var total; fn add(n) { total = total + n; count = count - 1; } \
                       fn main() { add(5); add(7); return total + count; }";
        assert_eq!(run(counter), Ok(13));
        assert_eq!(run("var m = -1; var o = OUT; fn main() { return m ^ o; }"), Ok(0xFEFF));
        assert_eq!(run("var g = 4; fn main() { var p: *word = &g; *p = 9; return g; }"), Ok(9));
        assert_eq!(run("var buf: u8[3]; fn main() { buf[2] = 7; var p: *u8 = buf; return p[2] + buf[0]; }"), Ok(7));
        let len = "fn len(s: *u8) { var n = 0; while s[n] != 0 { n = n + 1; } return n; } \
                   var msg: *u8 = \"hey\"; fn main() { return len(\"hello\") + len(\"\") + msg[1]; }";
        assert_eq!(run(len), Ok(5 + 'e' as u64));
        // A symbol too wide for a word starts a global cut to the word.
        let symbols = BTreeMap::from([("BIG".to_string(), 0x1_0005)]);
        let program = crate::compile("var g = BIG; fn main() {}", &symbols, 16).unwrap();
        assert_eq!(program.globals[0].data, [crate::ir::Datum::Word(5)]);
    }

    #[test]
    fn errors() {
        let err = |src: &str| run(src).unwrap_err();
        assert_eq!(err("fn main() {} fn main() {}"), "function main is defined twice");
        assert_eq!(err("fn main() { var x; var x; }"), "x is already declared");
        assert_eq!(err("fn main(a) { var a; }"), "a is already declared");
        assert_eq!(err("fn main() { return y; }"), "unknown name y");
        assert_eq!(err("fn main() { OUT = 1; }"), "OUT is not a variable");
        assert_eq!(err("fn main() { 1 = 1; }"), "only a variable, *p, or p[i] can be assigned");
        assert_eq!(
            err("fn main() { var x; return *x; }"),
            "only a pointer can be dereferenced; declare it with a pointer type such as *u8"
        );
        assert_eq!(err("fn main() { var x; return x[0]; }"), "only a pointer or an array can be indexed");
        assert_eq!(err("fn main(p: *u8) { return 1 + p; }"), "write the pointer first: p + n");
        assert_eq!(err("fn main() { var a: word[2]; a = 1; }"), "an array cannot be assigned");
        assert_eq!(err("fn main() { var a: word[2] = 1; }"), "an array cannot have an initial value");
        assert_eq!(err("fn main() { var a: word[0]; }"), "an array needs at least one element");
        assert_eq!(
            err("fn main() { var a: u8[0x8000]; var b: u8[0x8000]; }"),
            "the function's locals do not fit in memory"
        );
        assert_eq!(err("fn main(p: *u32) {}"), "u32 is wider than a 16-bit word");
        assert_eq!(err("fn main() { return &OUT; }"), "& needs a variable");
        assert_eq!(err("var g; var g; fn main() {}"), "global g is defined twice");
        assert_eq!(err("var a: u8[2] = 1; fn main() {}"), "an array cannot have an initial value");
        assert_eq!(err("var x = 1 + 2; fn main() {}"), "a global starts as a number, a symbol, or a string");
        assert_eq!(err("var p: *u32; fn main() {}"), "u32 is wider than a 16-bit word");
        assert_eq!(err("fn main() { g(); }"), "unknown function g");
        assert_eq!(err("fn f(a) {} fn main() { f(); }"), "f takes 1 arguments, not 0");
        assert_eq!(err("fn main() { break; }"), "break outside a loop");
        assert_eq!(err("fn main() { 1 + 2; }"), "this does nothing; only a call can stand alone");
        assert_eq!(err("fn main() { return 0x10000; }"), "65536 does not fit in a 16-bit word");
    }
}
