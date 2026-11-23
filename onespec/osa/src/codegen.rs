//! Turns the intermediate form into assembly, one recipe per operation.
//!
//! The intermediate form's stack is the machine stack, except at its top:
//! a constant, a frame address, or a load from either is not computed
//! until an operation takes it, and then straight into `a` or `b`; a
//! result stays in `a` until something needs the register. Values go to
//! memory, bottom first, only when they must: below an operation's
//! operands, if they are in registers; before a store or a call, a load
//! not yet made, so that it reads what it would have; and at labels,
//! jumps, and calls, where the whole stack is in memory. The generator
//! knows how many values are in memory at every point, so frame addresses
//! stay right as it grows.
//!
//! With `load_frame` and `store_frame`, a push or pop is a store or load
//! near `sp`, and `sp` moves only when it must: a drop leaves room for
//! the next push, and labels, jumps, calls, and returns move `sp` to the
//! stack's top; values to push at once get their room at once.
//!
//! A call: the caller pushes the arguments, first to last, and calls; the
//! callee pushes `link`, unless it calls nothing and so keeps it, and
//! makes room for its locals. Its frame, from `sp` up: locals, the saved
//! `link`, then the arguments, last first. The
//! callee returns its value in `a`; the caller drops the arguments.
//!
//! Only what can run is emitted: functions `main` calls, directly or not,
//! and operations some path reaches; a jump to the next operation is left
//! out.
//!
//! The program starts by moving `sp` (0 at reset) to the top of the
//! stack, calls `main`, and halts by jumping to itself, with `main`'s
//! value in `a`. A program with an interrupt function first jumps over
//! its entry, which the ISA's interrupt reaches (see `target`), and turns
//! interrupts on before it calls `main`.

use crate::ast::Elem;
use crate::interp::Machine;
use crate::ir::{Datum, Function, Global, Op, Program};
use crate::target::{Target, instructions, narrow};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Assembly for `program`, whose stack starts at `stack_top`. Its data,
/// each global padded to whole words, follows the code.
pub fn emit(program: &Program, t: &Target, stack_top: u64) -> Result<String, String> {
    let main = program.functions.iter().find(|f| f.name == "main").ok_or("there is no main function")?;
    if main.params != 0 {
        return Err("main takes no parameters".into());
    }
    let mut g =
        Gen { t, out: String::new(), mem: 0, vals: Vec::new(), depths: BTreeMap::new(), name: String::new(), lag: 0 };
    if let Some(name) = &program.interrupt {
        if let Some(r) = crate::target::INTERRUPT_RECIPES.iter().find(|r| t.recipe(r).is_none()) {
            return Err(format!("the target takes no interrupts: it has no {r} recipe"));
        }
        g.out += "# OSA: jump over the interrupt entry, which is where the ISA takes interrupts.\n";
        g.recipe("interrupt_start", "a", 0, "osa_start")?;
        g.out += "osa_interrupt:\n";
        g.recipe("interrupt_enter", "a", 0, "")?;
        g.to("call", &format!("osa_f_{name}"))?;
        g.recipe("interrupt_exit", "a", 0, "")?;
        g.out += "osa_start:\n";
    }
    g.out += "# OSA: start the stack, run main, and halt.\n";
    g.constant("adjust_sp", "a", g.word(stack_top))?;
    if program.interrupt.is_some() {
        g.recipe("interrupts_on", "a", 0, "")?;
    }
    g.to("call", "osa_f_main")?;
    g.out += "osa_halt:\n";
    g.recipe("halt", "a", 0, "osa_halt")?;
    let m = Machine { word_bits: t.word_bits, big_endian: t.big_endian, stack_top, max_steps: 0 };
    for f in reached(program) {
        g.function(&Function { body: crate::opt::optimize(&f.body, &m), ..f.clone() })?;
    }
    g.out = g.resolve()?;
    g.out += "\n# data\n";
    for global in &program.globals {
        g.out += &format!("{}:\n", label(&global.name));
        for d in &global.data {
            g.out += &match d {
                Datum::Word(v) => format!(".word {v}\n"),
                Datum::Address(name) => format!(".word {}\n", label(name)),
                Datum::Bytes(bytes) => {
                    let list: Vec<String> = bytes.iter().map(|b| format!("{b}")).collect();
                    format!(".byte {}\n", list.join(", "))
                }
                Datum::Zero(n) => format!(".zero {n}\n"),
            };
        }
        let (wb, size) = (t.word_bits as u64 / 8, size(global, t));
        if size % wb != 0 {
            g.out += &format!(".zero {}\n", wb - size % wb);
        }
    }
    Ok(g.out)
}

/// The functions `main` and the interrupt function call, directly or not,
/// and those two, in the program's order: the others are left out.
fn reached(program: &Program) -> Vec<&Function> {
    let mut names = alloc::vec!["main"];
    names.extend(program.interrupt.as_deref());
    let mut i = 0;
    while let Some(&name) = names.get(i) {
        for op in program.functions.iter().filter(|f| f.name == name).flat_map(|f| &f.body) {
            if let Op::Call(callee, _) = op {
                if !names.contains(&callee.as_str()) {
                    names.push(callee);
                }
            }
        }
        i += 1;
    }
    program.functions.iter().filter(|f| names.contains(&f.name.as_str())).collect()
}

/// Which of `body`'s operations can run: those after a jump or a return
/// that no jump reaches are left out.
fn live(body: &[Op]) -> Vec<bool> {
    let at = |l: &u32| body.iter().position(|op| op == &Op::Label(*l)).unwrap_or(body.len());
    let (mut live, mut todo) = (alloc::vec![false; body.len()], alloc::vec![0]);
    while let Some(i) = todo.pop() {
        if i >= body.len() || live[i] {
            continue;
        }
        live[i] = true;
        match &body[i] {
            Op::Jump(l) => todo.push(at(l)),
            Op::JumpIfZero(l) => todo.extend([at(l), i + 1]),
            Op::Return => {}
            _ => todo.push(i + 1),
        }
    }
    live
}

/// Whether a jump to `l` at `body[i]` would go to the next live operation
/// anyway: only labels, or what does not run, lie between.
fn falls_to(body: &[Op], live: &[bool], i: usize, l: u32) -> bool {
    let between = body.iter().zip(live).skip(i + 1);
    between.take_while(|(op, live)| matches!(op, Op::Label(_)) || !**live).any(|(op, _)| *op == Op::Label(l))
}

/// The bytes of `global`'s data, before padding.
fn size(global: &Global, t: &Target) -> u64 {
    let sizes = global.data.iter().map(|d| match d {
        Datum::Word(_) | Datum::Address(_) => t.word_bits as u64 / 8,
        Datum::Bytes(bytes) => bytes.len() as u64,
        Datum::Zero(n) => *n,
    });
    sizes.sum()
}

/// The bytes of data after the code: every global, padded to whole words.
pub fn data_bytes(program: &Program, t: &Target) -> u64 {
    program.globals.iter().map(|g| size(g, t).next_multiple_of(t.word_bits as u64 / 8)).sum()
}

/// Starts a line that stands for a recipe taking a label, until `resolve`.
const TO: &str = "\u{1}";

/// The recipe and label of a line that stands for one, until `resolve`.
fn to_label(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix(TO)?.split_once(' ')
}

/// The label of a global: a variable's, or a string's (named by number).
fn label(name: &str) -> String {
    if name.starts_with(|c: char| c.is_ascii_digit()) { format!("osa_s_{name}") } else { format!("osa_g_{name}") }
}

/// A value on the stack above those in memory: in a register, or not yet
/// computed, and then in no register until an operation takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Val {
    /// In the register playing this role, `a` or `b`.
    Reg(&'static str),
    Const(u64),
    /// A global's address.
    Global(String),
    /// The address of the byte this far above `sp` with no values in memory.
    Frame(u64),
    /// What a load of these bits finds at the address.
    Load(Box<Val>, u32),
}

/// What `spill` moves to memory, from below the values it keeps.
#[derive(PartialEq)]
enum Spill {
    /// Values in registers.
    Registers,
    /// And loads not yet made: a store or a call could change their answer.
    Loads,
    Everything,
}

struct Gen<'a> {
    t: &'a Target<'a>,
    out: String,
    /// Values on the stack in memory, below `vals`.
    mem: u64,
    /// Bytes `sp` lies below the stack's top, from drops not yet made.
    lag: u64,
    /// The values above those, bottom first.
    vals: Vec<Val>,
    /// Values on the stack, all in memory, at each label jumped to so far.
    depths: BTreeMap<u32, u64>,
    name: String,
}

impl<'a> Gen<'a> {
    fn wb(&self) -> u64 {
        self.t.word_bits as u64 / 8
    }

    /// `v` cut to a word, as recipes take constants.
    fn word(&self, v: u64) -> u64 {
        if self.t.word_bits == 64 { v } else { v & ((1 << self.t.word_bits) - 1) }
    }

    fn recipe(&mut self, name: &str, a: &str, k: impl core::fmt::Display, label: &str) -> Result<(), String> {
        let text = self.t.recipe(name).ok_or(format!("the target has no {name} recipe"))?;
        self.out += &self.t.fill(text, a, k, label);
        Ok(())
    }

    /// Emits `name`, which takes `label`, once every label's place is known.
    fn to(&mut self, name: &str, label: &str) -> Result<(), String> {
        self.t.recipe(name).ok_or(format!("the target has no {name} recipe"))?;
        self.out += &format!("{TO}{name} {label}\n");
        Ok(())
    }

    /// The code, with each recipe that takes a label as its narrowest
    /// version that reaches it. Places are counted with the widest, so
    /// that what is chosen reaches all the more.
    fn resolve(&self) -> Result<String, String> {
        let fill = |recipe: &str, label: &str| self.t.fill(recipe, "a", 0, label);
        let (mut at, mut labels, mut sites) = (0, BTreeMap::new(), Vec::new());
        for line in self.out.lines() {
            match (to_label(line), line.strip_suffix(':')) {
                (Some((name, label)), _) => {
                    sites.push(at);
                    at += instructions(&fill(self.t.recipe(name).unwrap_or(""), label)) as i64;
                }
                (None, Some(label)) => drop(labels.insert(label, at)),
                _ => at += instructions(line) as i64,
            }
        }
        let (mut out, mut sites) = (String::new(), sites.into_iter());
        for line in self.out.lines() {
            let Some((name, label)) = to_label(line) else {
                out += line;
                out += "\n";
                continue;
            };
            let d = labels.get(label).ok_or(format!("no label {label}"))? - sites.next().unwrap_or(0);
            let reaches = |(n, text): &&(&str, &str)| match narrow(n) {
                (base, Some(bits)) if base == name && bits < 64 => {
                    let half = 1i64 << (bits - 1);
                    (-half + instructions(&fill(text, label)) as i64 - 1..half).contains(&d)
                }
                _ => false,
            };
            let near = self.t.recipes.iter().filter(reaches).min_by_key(|(n, _)| narrow(n).1);
            out += &fill(near.map_or(self.t.recipe(name).unwrap_or(""), |(_, text)| text), label);
        }
        Ok(out)
    }

    /// Moves `sp` by `k` bytes, if it moves at all.
    fn adjust_sp(&mut self, k: u64) -> Result<(), String> {
        let k = self.word(k);
        if k == 0 { Ok(()) } else { self.constant("adjust_sp", "a", k) }
    }

    /// The recipe for `name`, which takes a constant, for `k`, and `k` as it
    /// takes it: its narrowest version that takes `k`, else itself, if the
    /// target has it.
    fn pick(&self, name: &str, k: u64) -> Option<(&'a str, String)> {
        let unused = 64 - self.t.word_bits;
        let s = ((k << unused) as i64) >> unused;
        let fits = |bits: u32| bits >= 64 || (-(1 << (bits - 1))..1 << (bits - 1)).contains(&s);
        let narrow = self.t.recipes.iter().filter_map(|(n, _)| match narrow(n) {
            (base, Some(bits)) if base == name && fits(bits) => Some((bits, *n)),
            _ => None,
        });
        match narrow.min() {
            Some((_, n)) => Some((n, format!("{s}"))),
            None => self.t.recipes.iter().find(|(n, _)| *n == name).map(|(n, _)| (*n, format!("{k}"))),
        }
    }

    /// Emits `name`, which takes a constant, for `k`.
    fn constant(&mut self, name: &str, role: &str, k: u64) -> Result<(), String> {
        let (name, k) = self.pick(name, k).ok_or(format!("the target has no {name} recipe"))?;
        self.recipe(name, role, k, "")
    }

    /// Where the stack's top is, above `sp`, with no values in memory.
    fn sp(&self) -> u64 {
        self.mem * self.wb() + self.lag
    }

    /// Drops values in memory, moving `sp` only when it must.
    fn drop_words(&mut self, n: u64) {
        self.mem -= n;
        self.lag += n * self.wb();
    }

    /// Moves `sp` to the stack's top.
    fn settle(&mut self) -> Result<(), String> {
        let lag = core::mem::take(&mut self.lag);
        self.adjust_sp(lag)
    }

    /// Pushes `role`: into the room drops left, if there is a recipe for it.
    fn push(&mut self, role: &str) -> Result<(), String> {
        self.mem += 1;
        if let Some((name, k)) = self.pick("store_frame", self.lag.wrapping_sub(self.wb())).filter(|_| self.lag > 0) {
            self.lag -= self.wb();
            return self.recipe(name, role, k, "");
        }
        self.settle()?;
        self.recipe("push", role, 0, "")
    }

    /// Pops into `role`, leaving `sp` where it is if there is a recipe for it.
    fn pop(&mut self, role: &str) -> Result<(), String> {
        if let Some((name, k)) = self.pick("load_frame", self.lag) {
            self.drop_words(1);
            return self.recipe(name, role, k, "");
        }
        self.settle()?;
        self.mem -= 1;
        self.recipe("pop", role, 0, "")
    }

    /// Computes `v` into the register `role`, changing no other.
    fn put(&mut self, v: Val, role: &str) -> Result<(), String> {
        match v {
            Val::Reg(r) if r == role => Ok(()),
            Val::Reg(_) if role == "b" => self.recipe("move", "a", 0, ""),
            Val::Reg(r) => {
                self.push(r)?;
                self.pop(role)
            }
            Val::Const(k) => self.constant("const", role, k),
            Val::Global(name) => self.recipe("const", role, label(&name), ""),
            Val::Frame(at) => self.constant("frame", role, self.word(at + self.sp())),
            Val::Load(at, bits) => {
                if let (Val::Frame(f), true) = (&*at, bits == self.t.word_bits) {
                    if let Some((name, k)) = self.pick("load_frame", self.word(f + self.sp())) {
                        return self.recipe(name, role, k, "");
                    }
                }
                self.put(*at, role)?;
                self.recipe(&format!("load{bits}"), role, 0, "")
            }
        }
    }

    /// A register no value in `vals` is in.
    fn free(&self) -> Result<&'static str, String> {
        let free = ["a", "b"].into_iter().find(|r| !self.vals.contains(&Val::Reg(r)));
        free.ok_or("OSA: no register is free".into())
    }

    /// Moves the bottom value of `vals` to memory.
    fn spill_one(&mut self) -> Result<(), String> {
        let v = self.vals.remove(0);
        let role = if let Val::Reg(r) = v { r } else { self.free()? };
        self.put(v, role)?;
        self.push(role)
    }

    /// Moves values to memory, bottom first, until none of `what` lies
    /// below the top `keep`.
    fn spill(&mut self, keep: usize, what: Spill) -> Result<(), String> {
        let spilled = |v: &Val| match v {
            Val::Reg(_) => true,
            Val::Load(..) => what != Spill::Registers,
            _ => what == Spill::Everything,
        };
        // Room for all at once, if pushes can fill it.
        let room = self.vals.len().saturating_sub(keep) as u64 * self.wb();
        if what == Spill::Everything && room > self.lag && self.pick("store_frame", 0).is_some() {
            self.adjust_sp(self.lag.wrapping_sub(room))?;
            self.lag = room;
        }
        while self.vals[..self.vals.len().saturating_sub(keep)].iter().any(spilled) {
            self.spill_one()?;
        }
        Ok(())
    }

    /// Takes the top two values, the one below into `a` and the top into
    /// `b`; or the other way around, if the order does not matter.
    fn operands(&mut self, commutative: bool) -> Result<(), String> {
        use Val::Reg;
        self.spill(2, Spill::Registers)?;
        let (y, x) = (self.vals.pop(), self.vals.pop());
        match (x, y) {
            (Some(Reg("a")), Some(y)) => self.put(y, "b"),
            (Some(Reg("b")), Some(y)) if commutative => self.put(y, "a"),
            (Some(x), Some(Reg("b"))) if x != Reg("b") => self.put(x, "a"),
            (Some(x), Some(Reg("a"))) if commutative => self.put(x, "b"),
            (Some(x @ Reg(_)), Some(y)) => {
                // x is in b: through memory.
                self.vals.extend([x, y]);
                self.spill(0, Spill::Everything)?;
                self.pop("b")?;
                self.pop("a")
            }
            (Some(x), Some(Reg("a"))) => {
                self.put(Reg("a"), "b")?;
                self.put(x, "a")
            }
            (Some(x), Some(y)) => {
                self.put(x, "a")?;
                self.put(y, "b")
            }
            (None, Some(Reg("a"))) if commutative => self.pop("b"),
            (None, Some(Reg("a"))) => {
                self.put(Reg("a"), "b")?;
                self.pop("a")
            }
            (None, Some(y)) => {
                self.pop("a")?;
                self.put(y, "b")
            }
            (_, None) => {
                self.pop("b")?;
                self.pop("a")
            }
        }
    }

    /// Takes the top value into `a`, with the rest of the stack in memory.
    fn top(&mut self) -> Result<(), String> {
        self.spill(1, Spill::Everything)?;
        self.top_in_a()
    }

    /// Takes the top value into `a`, where no other value is.
    fn top_in_a(&mut self) -> Result<(), String> {
        match self.vals.pop() {
            Some(v) => self.put(v, "a"),
            None => self.pop("a"),
        }
    }

    /// A jump label: `osa_l_` keeps it apart from functions (`osa_f_`),
    /// globals (`osa_g_`), and strings (`osa_s_`), and the number after
    /// the last `_` apart from other functions' labels.
    fn label(&self, l: u32) -> String {
        format!("osa_l_{}_{l}", self.name)
    }

    fn bits(&self, e: Elem) -> u32 {
        match e {
            Elem::Word => self.t.word_bits,
            Elem::U(bits) => bits,
        }
    }

    fn function(&mut self, f: &Function) -> Result<(), String> {
        let (wb, n) = (self.wb(), f.params as u64);
        let locals = f.frame - n * wb;
        (self.name, self.mem) = (f.name.clone(), 0);
        self.depths.clear();
        self.out += &format!("\n# fn {}\nosa_f_{}:\n", f.name, f.name);
        let saves = f.body.iter().any(|op| matches!(op, Op::Call(..)));
        let link = if saves { wb } else { 0 };
        match self.pick("store_frame", locals).filter(|_| saves) {
            Some((name, k)) => {
                self.adjust_sp(0u64.wrapping_sub(locals + wb))?;
                self.recipe(name, "link", k, "")?;
            }
            None => {
                if saves {
                    self.recipe("push", "link", 0, "")?;
                }
                self.adjust_sp(0u64.wrapping_sub(locals))?;
            }
        }
        let live = live(&f.body);
        for (i, op) in f.body.iter().enumerate() {
            if !live[i] {
                continue;
            }
            match op {
                Op::Const(k) => self.vals.push(Val::Const(*k)),
                Op::Global(name) => self.vals.push(Val::Global(name.clone())),
                Op::Frame(off) => {
                    // Parameters lie above the saved link, last first.
                    let at = if *off < n * wb { locals + link + (n - 1 - off / wb) * wb } else { off - n * wb };
                    self.vals.push(Val::Frame(at));
                }
                Op::Load(e) => {
                    let bits = self.bits(*e);
                    match self.vals.pop() {
                        Some(Val::Reg(r)) => {
                            self.recipe(&format!("load{bits}"), r, 0, "")?;
                            self.vals.push(Val::Reg(r));
                        }
                        Some(v) => self.vals.push(Val::Load(v.into(), bits)),
                        None => {
                            self.pop("a")?;
                            self.recipe(&format!("load{bits}"), "a", 0, "")?;
                            self.vals.push(Val::Reg("a"));
                        }
                    }
                }
                Op::Store(e) => {
                    self.spill(2, Spill::Loads)?;
                    let n = self.vals.len();
                    if let Some(&Val::Frame(at)) = self.vals.get(n.wrapping_sub(2)).filter(|_| *e == Elem::Word) {
                        if let Some((name, k)) = self.pick("store_frame", self.word(at + self.sp())) {
                            let v = self.vals.pop().expect("the value is above the address");
                            self.vals.pop();
                            self.put(v, "a")?;
                            self.recipe(name, "a", k, "")?;
                            continue;
                        }
                    }
                    self.operands(false)?;
                    self.recipe(&format!("store{}", self.bits(*e)), "a", 0, "")?;
                }
                Op::Swap if self.vals.len() >= 2 => {
                    let n = self.vals.len();
                    self.vals.swap(n - 1, n - 2);
                }
                Op::Swap => {
                    self.spill(0, Spill::Everything)?;
                    self.pop("a")?;
                    self.pop("b")?;
                    self.vals.extend([Val::Reg("a"), Val::Reg("b")]);
                }
                Op::Drop => match self.vals.pop() {
                    // A load still happens, in case it reads a device.
                    Some(v @ Val::Load(..)) => self.put(v, self.free()?)?,
                    Some(_) => {}
                    None => self.drop_words(1),
                },
                Op::Label(l) => {
                    self.spill(0, Spill::Everything)?;
                    self.settle()?;
                    if let Some(&d) = self.depths.get(l) {
                        self.mem = d;
                    }
                    self.out += &format!("{}:\n", self.label(*l));
                }
                Op::Jump(l) => {
                    self.spill(0, Spill::Everything)?;
                    self.settle()?;
                    self.depths.insert(*l, self.mem);
                    if !falls_to(&f.body, &live, i, *l) {
                        self.to("jump", &self.label(*l))?;
                    }
                }
                Op::JumpIfZero(l) => {
                    self.top()?;
                    self.settle()?;
                    self.depths.insert(*l, self.mem);
                    self.to("branch_zero", &self.label(*l))?;
                }
                Op::Call(name, args) => {
                    self.spill(0, Spill::Everything)?;
                    self.settle()?;
                    self.to("call", &format!("osa_f_{name}"))?;
                    self.drop_words(*args as u64);
                    self.vals.push(Val::Reg("a"));
                }
                Op::Return => {
                    self.top()?;
                    let top = locals + self.sp();
                    self.lag = 0;
                    match self.pick("load_frame", top).filter(|_| saves) {
                        Some((name, k)) => {
                            self.recipe(name, "link", k, "")?;
                            self.adjust_sp(top + wb)?;
                        }
                        None => {
                            self.adjust_sp(top)?;
                            if saves {
                                self.recipe("pop", "link", 0, "")?;
                            }
                        }
                    }
                    self.recipe("return", "a", 0, "")?;
                }
                _ => {
                    let name = match op {
                        Op::Add => "add",
                        Op::Sub => "sub",
                        Op::And => "and",
                        Op::Or => "or",
                        Op::Xor => "xor",
                        Op::Shl => "shl",
                        Op::ShrU => "shru",
                        Op::ShrS => "shrs",
                        Op::Eq => "eq",
                        Op::LtS => "lts",
                        _ => "ltu",
                    };
                    if let Some(&Val::Const(k)) = self.vals.last() {
                        // With a constant: x - k is x + -k; a shift by W or more is not.
                        let (name, k) = if name == "sub" { ("add", self.word(k.wrapping_neg())) } else { (name, k) };
                        let small = !name.starts_with("sh") || k < self.t.word_bits as u64;
                        if let Some((name, k)) = self.pick(&format!("{name}_k"), k).filter(|_| small) {
                            self.spill(2, Spill::Registers)?;
                            self.vals.pop();
                            self.top_in_a()?;
                            self.recipe(name, "a", k, "")?;
                            self.vals.push(Val::Reg("a"));
                            continue;
                        }
                    }
                    self.operands(matches!(op, Op::Add | Op::And | Op::Or | Op::Xor | Op::Eq))?;
                    self.recipe(name, "a", 0, "")?;
                    self.vals.push(Val::Reg("a"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alloc::collections::BTreeMap;
    use alloc::string::ToString;

    /// A made-up target whose recipes name what they do.
    pub(crate) fn target() -> Target<'static> {
        const R: &[(&str, &str)] = &[
            ("adjust_sp", "SP+= {k}"),
            ("call", "CALL {label}"),
            ("jump", "JUMP {label}"),
            ("jump_s4", "J {label}"),
            ("halt", "HALT {label}"),
            ("branch_zero", "BZ {a} {label}"),
            ("push", "PUSH {a}"),
            ("pop", "POP {a}"),
            ("const", "{a} = {k}"),
            ("frame", "{a} = SP+{k}"),
            ("frame_s4", "{a} = sp+{k}"),
            ("load_frame_s4", "{a} = [sp+{k}]"),
            ("store_frame_s4", "[sp+{k}] = {a}"),
            ("load16", "{a} = [{a}]"),
            ("store16", "[{a}] = {b}"),
            ("add", "{a} += {b}"),
            ("sub", "{a} -= {b}"),
            ("xor", "{a} ^= {b}"),
            ("move", "{b} = {a}"),
            ("shl", "{a} <<= {b}"),
            ("shl_k", "{a} <<= {k}"),
            ("add_k_s4", "{a} += {k}"),
            ("eq", "{a} == {b}"),
            ("lts", "{a} <s {b}"),
            ("ltu", "{a} <u {b}"),
            ("return", "RET"),
            ("interrupt_start", "START {label}"),
            ("interrupt_enter", "SAVE"),
            ("interrupt_exit", "RESTORE"),
            ("interrupts_on", "EI"),
        ];
        const REGS: &[(&str, &str)] = &[("sp", "sp"), ("link", "lr"), ("a", "A"), ("b", "B"), ("t", "T"), ("u", "U")];
        Target { word_bits: 16, big_endian: false, registers: REGS, recipes: R }
    }

    #[test]
    fn an_interrupt_function_is_entered_where_the_isa_takes_interrupts() {
        let src = "var n; fn bump() { n = n + 1; } interrupt fn tick() { bump(); } fn main() { return n; }";
        let program = crate::compile(src, &BTreeMap::new(), 16).unwrap();
        let asm = emit(&program, &target(), 0x8000).unwrap();
        let start = [
            "# OSA: jump over the interrupt entry, which is where the ISA takes interrupts.",
            "START osa_start",
            "osa_interrupt:",
            "SAVE",
            "CALL osa_f_tick",
            "RESTORE",
            "osa_start:",
            "# OSA: start the stack, run main, and halt.",
            "SP+= 32768",
            "EI",
            "CALL osa_f_main",
        ];
        assert_eq!(asm.lines().take(start.len()).collect::<Vec<_>>(), start);
        // What only the interrupt function calls is emitted too.
        assert!(asm.contains("\nosa_f_bump:\n"), "{asm}");
        let some: Vec<(&str, &str)> =
            target().recipes.iter().copied().filter(|(n, _)| *n != "interrupt_exit").collect();
        let t = Target { recipes: &some, ..target() };
        assert_eq!(
            emit(&program, &t, 0),
            Err("the target takes no interrupts: it has no interrupt_exit recipe".into())
        );
    }

    /// Runs `target()`'s assembly, of a program without globals, and returns
    /// `A` when it halts.
    fn run(asm: &str) -> u64 {
        let lines: Vec<&str> = asm.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
        let at = |l: &str| lines.iter().position(|x| x.strip_suffix(':') == Some(l)).unwrap() as u64;
        let (mut r, mut mem, mut pc) = (BTreeMap::from([("sp", 0)]), BTreeMap::<u64, u64>::new(), 0);
        let m = crate::interp::Machine { word_bits: 16, big_endian: false, stack_top: 0, max_steps: 0 };
        for _ in 0..100_000 {
            let w: Vec<&str> = lines[pc as usize].split(' ').collect();
            pc += 1;
            let v = |r: &BTreeMap<&str, u64>, x: &str| {
                r.get(x).copied().unwrap_or_else(|| m.mask(x.parse::<i64>().unwrap() as u64))
            };
            let ops = [
                ("+=", Op::Add),
                ("-=", Op::Sub),
                ("^=", Op::Xor),
                ("<<=", Op::Shl),
                ("==", Op::Eq),
                ("<s", Op::LtS),
                ("<u", Op::LtU),
            ];
            let binary = |op| ops.iter().find(|(name, _)| *name == op).map(|(_, op)| op);
            match w[..] {
                [_] if w[0].ends_with(':') => {}
                ["HALT", _] => return r["A"],
                ["RET"] => pc = r["lr"],
                ["CALL", l] => (r.insert("lr", pc), pc = at(l)).1,
                ["JUMP" | "J", l] => pc = at(l),
                ["BZ", x, l] => pc = if r[x] == 0 { at(l) } else { pc },
                ["SP+=", k] => drop(r.insert("sp", m.mask(r["sp"] + v(&r, k)))),
                ["PUSH", x] => {
                    r.insert("sp", m.mask(r["sp"].wrapping_sub(2)));
                    mem.insert(r["sp"], r[x]);
                }
                ["POP", x] => {
                    r.insert(x, mem[&r["sp"]]);
                    r.insert("sp", m.mask(r["sp"] + 2));
                }
                [x, "=", y] if y.starts_with("[sp+") => {
                    r.insert(x, mem.get(&(r["sp"] + v(&r, &y[4..y.len() - 1]))).copied().unwrap_or(0));
                }
                [x, "=", y] if x.starts_with("[sp+") => drop(mem.insert(r["sp"] + v(&r, &x[4..x.len() - 1]), r[y])),
                [x, "=", y] if y.starts_with('[') => drop(r.insert(x, mem.get(&r[&y[1..2]]).copied().unwrap_or(0))),
                [x, "=", y] if y.to_uppercase().starts_with("SP+") => {
                    r.insert(x, m.mask(r["sp"].wrapping_add(y[3..].parse::<i64>().unwrap() as u64)));
                }
                [x, "=", y] if x.starts_with('[') => drop(mem.insert(r[&x[1..2]], r[y])),
                [x, "=", y] => drop(r.insert(x, v(&r, y))),
                [x, op, y] => drop(r.insert(x, m.binary(binary(op).unwrap(), r[x], v(&r, y)))),
                _ => panic!("{}", lines[pc as usize - 1]),
            }
        }
        panic!("gave up")
    }

    /// Compiled code gives what the interpreter does, whatever is where.
    #[test]
    fn values_wherever_they_are() {
        for body in [
            "var x = 9; var y = 4; return (x - y) - (y - 1);",
            "var x = 9; return 20 - x - f(x) - (f(1) - f(x));",
            "var x = 9; return -x + (x <s 3) + (3 <u x) + (x >s 3) + ((x == 9 ? 5 : 6) - 1);",
            "var w: word[3]; var p: *word = w; w[1] = 5; p[2] = *(p + 1) - 1; return w[2] - w[1] + w[0];",
            "var x = 1; var p: *word = &x; *p = *p - f(*p) - 2; return x;",
            "var x = 9; return 30 - (x - 1) - (x <s (x - 3));",
            "var i = 2; var w: word[4]; w[i] = 7; w[i - 1] = 1; return w[i] + (i << 3) + w[1] - (i - 9);",
            "var x = 9; var c = x == 9; return -(c ? 5 : 6) + ((c ? 5 : 6) >s 4) - ((c ? 5 : 6) - x);",
        ] {
            let src = format!("fn f(n) {{ return n - 10; }} fn main() {{ {body} }}");
            let program = crate::compile(&src, &BTreeMap::new(), 16).unwrap();
            let m = crate::interp::Machine { word_bits: 16, big_endian: false, stack_top: 0, max_steps: 10_000 };
            let want = m.run_program(&program, 0, &mut BTreeMap::new()).unwrap();
            assert_eq!(run(&emit(&program, &target(), 0).unwrap()), want, "{body}");
        }
    }

    /// A symbol's value may not fit in a word (the size of a memory that
    /// fills the address space); compiled code uses it as the interpreter
    /// does, cut to the word.
    #[test]
    fn symbols_wider_than_a_word() {
        let symbols = BTreeMap::from([("BIG".to_string(), 0x1_0000), ("ALL".to_string(), u64::MAX)]);
        for body in ["var x = 5; return x >=u BIG;", "if BIG { return 1; } return 2;", "var x = 5; return x <=u ALL;"] {
            let src = format!("fn main() {{ {body} }}");
            let program = crate::compile(&src, &symbols, 16).unwrap();
            let m = crate::interp::Machine { word_bits: 16, big_endian: false, stack_top: 0, max_steps: 10_000 };
            let want = m.run_program(&program, 0, &mut BTreeMap::new()).unwrap();
            assert_eq!(run(&emit(&program, &target(), 0).unwrap()), want, "{body}");
        }
    }

    #[test]
    fn frames_and_calls() {
        let program = crate::compile(
            "fn f(x, y) { var z = y; return x + z; } fn main() { return f(1, 2); }",
            &BTreeMap::new(),
            16,
        )
        .unwrap();
        let asm = emit(&program, &target(), 0x8000).unwrap();
        let f: Vec<&str> = asm.split("# fn ").nth(1).unwrap().lines().collect();
        assert_eq!(
            asm.lines().take(4).collect::<Vec<_>>(),
            ["# OSA: start the stack, run main, and halt.", "SP+= 32768", "CALL osa_f_main", "osa_halt:"]
        );
        // f: one local (z), then y, then x; it calls nothing, so it keeps
        // link. No value goes through memory: each is loaded where it is used.
        assert_eq!(
            f[..10].join("\n"),
            "f\nosa_f_f:\nSP+= 65534\n\
             A = [sp+2]\n[sp+0] = A\nA = [sp+4]\nB = [sp+0]\nA += B\nSP+= 2\nRET"
        );
        // main reserves room for both arguments at once, and drops them as
        // it returns.
        assert!(asm.contains("SP+= 65532\nA = 1\n[sp+2] = A\nA = 2\n[sp+0] = A\n"), "{asm}");
        assert!(asm.contains("CALL osa_f_f\nlr = [sp+4]\nSP+= 6\nRET\n"), "{asm}");
        // Labels never collide, whatever the names: a function `s` beside
        // strings, `g_x` beside a global `x_1`, `f_x` beside a function `x_1`.
        for src in [
            "fn s(x) { if x { return 1; } return 2; } fn main() { var p: *u8 = \"hi\"; var q: *u8 = \"yo\"; return s(0); }",
            "var x_1; fn g_x(a) { while a { a = a + 1; } } fn main() { g_x(2); return x_1; }",
            "fn x_1() {} fn f_x(a) { if a { x_1(); } } fn main() { f_x(1); }",
        ] {
            let asm = emit(&crate::compile(src, &BTreeMap::new(), 16).unwrap(), &target(), 0).unwrap();
            let labels: Vec<&str> = asm.lines().filter(|l| l.ends_with(':')).collect();
            let mut unique = labels.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(labels.len(), unique.len(), "{asm}");
        }
        // Only what runs: no unused function, nothing after a return, and
        // no jump to the next operation.
        let src = "fn unused() {} fn main() { var x; if x { return 2; } else { return 3; } }";
        let asm = emit(&crate::compile(src, &BTreeMap::new(), 16).unwrap(), &target(), 0).unwrap();
        assert!(!asm.contains("unused") && asm.matches("RET").count() == 2, "{asm}");
        let asm =
            emit(&crate::compile("fn main() { var x; if x {} }", &BTreeMap::new(), 16).unwrap(), &target(), 0).unwrap();
        assert!(!asm.contains("JUMP"), "{asm}");
        // A jump within 8 instructions back or 7 ahead is the narrow one.
        let src = "fn main() { var i = 3; while i { i = i - 1; } while i { i = i + i + i + i + 1; } return i; }";
        let asm = emit(&crate::compile(src, &BTreeMap::new(), 16).unwrap(), &target(), 0).unwrap();
        assert!(asm.contains("J osa_l_main_1\n") && asm.contains("JUMP osa_l_main_3\n"), "{asm}");
        let no_main = Program { functions: program.functions[..1].to_vec(), globals: Vec::new(), interrupt: None };
        assert_eq!(emit(&no_main, &target(), 0).unwrap_err(), "there is no main function".to_string());
    }
}
