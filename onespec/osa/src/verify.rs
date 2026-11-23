//! Checks an ISA's recipes by running each one on edge-case values and
//! comparing the result with the interpreter's: a wrong recipe fails the
//! build, like a wrong encoding does.

use crate::interp;
use crate::ir::Op;
pub use crate::target::Target;
use crate::target::instructions;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// Runs assembly on the ISA.
pub trait Runner {
    /// Assembles `program`, sets the registers by role and the memory, and
    /// runs it from address 0 until it reaches its end, or halts by jumping
    /// to itself. Returns every role's register, memory, every byte read
    /// other than to fetch instructions, and every byte written.
    fn run(&mut self, program: &str, registers: &[(&str, u64)], memory: &[(u64, u8)]) -> Result<Outcome, String>;
}

pub struct Outcome {
    pub registers: BTreeMap<String, u64>,
    pub memory: BTreeMap<u64, u8>,
    /// The address of every byte read, other than to fetch instructions, in
    /// the order read.
    pub reads: Vec<u64>,
    /// Every byte written, with its address, in the order written.
    pub writes: Vec<(u64, u8)>,
    /// Whether it stopped by jumping to itself, before its end.
    pub halted: bool,
}

impl Outcome {
    fn byte(&self, addr: u64) -> u64 {
        self.memory.get(&addr).copied().unwrap_or(0) as u64
    }
}

/// Where the stack pointer starts, and where loads and stores go.
const SP: u64 = 0x300;
const DATA: u64 = 0x200;

impl Target<'_> {
    fn machine(&self) -> interp::Machine {
        interp::Machine { word_bits: self.word_bits, big_endian: self.big_endian, stack_top: SP, max_steps: 0 }
    }

    fn bytes(&self, bits: u32, v: u64) -> Vec<u8> {
        let mut b: Vec<u8> = (0..bits / 8).rev().map(|i| (v >> (8 * i)) as u8).collect();
        if !self.big_endian {
            b.reverse();
        }
        b
    }

    /// Values worth trying: zero, small numbers, extremes, and patterns.
    fn values(&self) -> Vec<u64> {
        let m = self.machine();
        let top = 1 << (self.word_bits - 1);
        let w = self.word_bits as u64;
        vec![0, 1, 2, 7, w - 1, w, top, top - 1, m.mask(u64::MAX), m.mask(u64::MAX - 1), m.mask(0x5A5A_5A5A_5A5A_5A5A)]
    }
}

/// How far ahead and back, in instructions from its first, a recipe of
/// `n` instructions that takes a label reaches: as far as its narrow
/// version promises, or no farther than it is tried.
fn reach(narrow: Option<u32>, n: usize) -> (usize, usize) {
    match narrow {
        Some(bits) => ((1 << (bits - 1)) - 1, ((1 << (bits - 1)) + 1usize).saturating_sub(n)),
        None => (0, 0),
    }
}

/// Exactly `n` instructions that change only `t`, for a label to be that
/// far away, made of the target's `const` and `frame` recipes.
fn pad(t: &Target, n: usize) -> Result<String, String> {
    let fillers: Vec<String> = t
        .recipes
        .iter()
        .filter(|(name, _)| matches!(crate::target::narrow(name).0, "const" | "frame"))
        .map(|(_, text)| t.fill(text, "t", 0, ""))
        .collect();
    // ends[i]: a filler that ends some run of exactly i instructions.
    let mut ends: Vec<Option<&String>> = vec![None; n + 1];
    for i in 1..=n {
        ends[i] = fillers.iter().find(|f| {
            let k = instructions(f);
            (1..=i).contains(&k) && (k == i || ends[i - k].is_some())
        });
    }
    let (mut text, mut i) = (String::new(), n);
    while i > 0 {
        let filler = ends[i].ok_or(format!("cannot make exactly {n} instructions that change only t"))?;
        text += filler;
        i -= instructions(filler);
    }
    Ok(text)
}

/// Every problem with `target`'s recipes, at most one per recipe.
pub fn verify(target: &Target, runner: &mut dyn Runner) -> Vec<String> {
    let mut errors = Vec::new();
    for (name, recipe) in target.recipes {
        if let Err(e) = check(target, runner, name, recipe) {
            errors.push(format!("recipe {name}: {e}"));
        }
    }
    errors
}

/// The input registers: every role gets a distinct value.
fn inputs(a: u64, b: u64) -> Vec<(&'static str, u64)> {
    vec![("sp", SP), ("link", 0x55), ("a", a), ("b", b), ("t", 0x66), ("u", 0x77)]
}

/// Fails unless every role except `changed` kept its input value.
fn kept(out: &Outcome, ins: &[(&str, u64)], changed: &[&str]) -> Result<(), String> {
    for (role, v) in ins.iter().filter(|(r, _)| !changed.contains(r) && *r != "t" && *r != "u") {
        if out.registers[*role] != *v {
            return Err(format!("changed {role} from {v:#x} to {:#x}", out.registers[*role]));
        }
    }
    Ok(())
}

/// Runs `program`, which must reach its end, read the bytes at `reads` and
/// write those at `writes` (each in increasing order), each once, and no
/// others: a device sees every access.
fn run(
    runner: &mut dyn Runner,
    program: &str,
    ins: &[(&str, u64)],
    mem: &[(u64, u8)],
    reads: &[u64],
    writes: &[u64],
) -> Result<Outcome, String> {
    let out = runner.run(&(String::from(program) + "end:\n"), ins, mem)?;
    if out.halted {
        return Err("halted before the end".to_string());
    }
    let mut read = out.reads.clone();
    read.sort();
    if read != reads {
        return Err(format!("read the bytes at {} instead of {}", addresses(&read), addresses(reads)));
    }
    let mut wrote: Vec<u64> = out.writes.iter().map(|&(addr, _)| addr).collect();
    wrote.sort();
    if wrote != writes {
        return Err(format!("wrote the bytes at {} instead of {}", addresses(&wrote), addresses(writes)));
    }
    Ok(out)
}

fn addresses(list: &[u64]) -> String {
    let list: Vec<String> = list.iter().map(|addr| format!("{addr:#x}")).collect();
    format!("[{}]", list.join(", "))
}

fn expect(what: String, got: u64, want: u64) -> Result<(), String> {
    if got == want { Ok(()) } else { Err(format!("{what} gave {got:#x}, not {want:#x}")) }
}

fn binary_op(name: &str) -> Option<Op> {
    Some(match name {
        "add" => Op::Add,
        "sub" => Op::Sub,
        "and" => Op::And,
        "or" => Op::Or,
        "xor" => Op::Xor,
        "shl" => Op::Shl,
        "shru" => Op::ShrU,
        "shrs" => Op::ShrS,
        "eq" => Op::Eq,
        "lts" => Op::LtS,
        "ltu" => Op::LtU,
        _ => return None,
    })
}

fn check(t: &Target, runner: &mut dyn Runner, name: &str, recipe: &str) -> Result<(), String> {
    let m = t.machine();
    let wb = t.word_bits / 8;
    let width = |prefix: &str| name.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok());
    let (base, narrow) = crate::target::narrow(name);
    // Constants to try, as the recipe takes them and as words, `step` apart
    // at a narrow recipe's ends.
    let constants = |step: i64| -> Vec<(String, u64)> {
        match narrow {
            Some(bits) => {
                let half = 1i64 << (bits - 1);
                [-half, -step, 0, step, half - step].iter().map(|&k| (format!("{k}"), m.mask(k as u64))).collect()
            }
            None => t.values().into_iter().map(|k| k - k % step as u64).map(|k| (format!("{k}"), k)).collect(),
        }
    };
    if let Some(op) = base.strip_suffix("_k").and_then(binary_op) {
        // A shift takes every amount below the word width that it fits.
        let ks = match op {
            Op::Shl | Op::ShrU | Op::ShrS => {
                let fits = |k: &u64| narrow.is_none_or(|bits| *k < 1 << (bits - 1));
                (0..t.word_bits as u64).filter(fits).map(|k| (format!("{k}"), k)).collect()
            }
            _ => constants(1),
        };
        for a in t.values() {
            for (text, k) in ks.iter().cloned() {
                let ins = inputs(a, 0x22);
                let out = run(runner, &t.fill(recipe, "a", &text, ""), &ins, &[], &[], &[])?;
                expect(format!("{a:#x}, k = {text}"), out.registers["a"], m.binary(&op, a, k))?;
                kept(&out, &ins, &["a"])?;
            }
        }
        return Ok(());
    }
    if let Some(op) = binary_op(name) {
        for a in t.values() {
            for b in t.values() {
                let ins = inputs(a, b);
                let out = run(runner, &t.fill(recipe, "a", 0, ""), &ins, &[], &[], &[])?;
                expect(format!("{a:#x}, {b:#x}"), out.registers["a"], m.binary(&op, a, b))?;
                kept(&out, &ins, &["a"])?;
            }
        }
        return Ok(());
    }
    match base {
        "const" | "frame" | "adjust_sp" => {
            for ((text, k), into) in constants(1).into_iter().flat_map(|k| [(k.clone(), "a"), (k, "b")]) {
                let ins = inputs(0x11, 0x22);
                let out = run(runner, &t.fill(recipe, into, &text, ""), &ins, &[], &[], &[])?;
                let (role, want) = match base {
                    "const" => (into, k),
                    "frame" => (into, m.mask(SP + k)),
                    _ => ("sp", m.mask(SP + k)),
                };
                expect(format!("k = {text}, into {into}"), out.registers[role], want)?;
                kept(&out, &ins, &[role])?;
            }
        }
        "load_frame" | "store_frame" => {
            // Words in the frame, between bytes that tell each apart.
            let v = m.mask(0x8123_4567_89AB_CDEF);
            let roles = |k: (String, u64)| [(k.clone(), "a"), (k.clone(), "b"), (k, "link")];
            for ((text, k), role) in constants(wb as i64).into_iter().flat_map(roles) {
                let at = m.mask(SP + k);
                let near: Vec<(u64, u8)> =
                    (0..3 * wb as u64).map(|i| (m.mask(at + i - wb as u64), 0x80 | i as u8)).collect();
                let word: Vec<(u64, u8)> = (at..).zip(t.bytes(t.word_bits, v)).collect();
                let what = format!("k = {text}, with {role}");
                if base == "load_frame" {
                    let ins = inputs(0x11, 0x22);
                    let read: Vec<u64> = word.iter().map(|&(addr, _)| addr).collect();
                    let out =
                        run(runner, &t.fill(recipe, role, &text, ""), &ins, &[&near[..], &word].concat(), &read, &[])?;
                    expect(what, out.registers[role], v)?;
                    kept(&out, &ins, &[role])?;
                } else {
                    let mut ins = inputs(0x11, 0x22);
                    ins.iter_mut().find(|(r, _)| *r == role).unwrap().1 = v;
                    let wrote: Vec<u64> = word.iter().map(|&(addr, _)| addr).collect();
                    let out = run(runner, &t.fill(recipe, role, &text, ""), &ins, &near, &[], &wrote)?;
                    for &(addr, before) in &near {
                        let want = word.iter().find(|(a, _)| *a == addr).map_or(before, |(_, byte)| *byte);
                        expect(format!("{what}, the byte at {addr:#x}"), out.byte(addr), want as u64)?;
                    }
                    kept(&out, &ins, &[])?;
                }
            }
        }
        "move" => {
            for v in t.values() {
                let ins = inputs(v, 0x22);
                let out = run(runner, &t.fill(recipe, "a", 0, ""), &ins, &[], &[], &[])?;
                expect(format!("{v:#x}"), out.registers["b"], v)?;
                kept(&out, &ins, &["b"])?;
            }
        }
        "push" | "pop" => {
            for role in ["a", "b", "link"] {
                let v = m.mask(0x8123_4567_89AB_CDEF);
                let mut ins = inputs(0x11, 0x22);
                let at = if name == "push" { SP - wb as u64 } else { SP };
                let mem: Vec<(u64, u8)> = (at..).zip(t.bytes(t.word_bits, v)).collect();
                if name == "push" {
                    ins.iter_mut().find(|(r, _)| *r == role).unwrap().1 = v;
                }
                // A push writes the word; a pop starts from it, and reads it.
                let word: Vec<u64> = mem.iter().map(|&(addr, _)| addr).collect();
                let (given, read, wrote): (&[(u64, u8)], &[u64], &[u64]) = match name {
                    "push" => (&[], &[], &word),
                    _ => (&mem, &word, &[]),
                };
                let out = run(runner, &t.fill(recipe, role, 0, ""), &ins, given, read, wrote)?;
                let sp = if name == "push" { at } else { SP + wb as u64 };
                expect(format!("with {role}, sp"), out.registers["sp"], sp)?;
                if name == "push" {
                    for (addr, byte) in &mem {
                        expect(format!("with {role}, the byte at {addr:#x}"), out.byte(*addr), *byte as u64)?;
                    }
                } else {
                    expect(format!("with {role}"), out.registers[role], v)?;
                }
                kept(&out, &ins, &[role, "sp"])?;
            }
        }
        _ if width("load").is_some() => {
            let bits = width("load").unwrap();
            let mem: Vec<(u64, u8)> = (DATA - 2..DATA + 10).map(|a| (a, 0x80 | a as u8)).collect();
            for (off, role) in [(0, "a"), (1, "a"), (0, "b"), (1, "b")] {
                let ins = if role == "a" { inputs(DATA + off, 0x22) } else { inputs(0x11, DATA + off) };
                let read: Vec<u64> = (DATA + off..DATA + off + bits as u64 / 8).collect();
                let out = run(runner, &t.fill(recipe, role, 0, ""), &ins, &mem, &read, &[])?;
                let bytes = &mem[2 + off as usize..2 + off as usize + bits as usize / 8];
                let mut want = 0;
                for &(_, byte) in
                    if t.big_endian { bytes.to_vec() } else { bytes.iter().rev().copied().collect() }.iter()
                {
                    want = (want << 8) | byte as u64;
                }
                expect(format!("at {:#x}, in {role}", DATA + off), out.registers[role], want)?;
                kept(&out, &ins, &[role])?;
            }
        }
        _ if width("store").is_some() => {
            let bits = width("store").unwrap();
            let mem: Vec<(u64, u8)> = (DATA - 2..DATA + 10).map(|a| (a, 0x80 | a as u8)).collect();
            for v in t.values() {
                let ins = inputs(DATA, v);
                let out = run(
                    runner,
                    &t.fill(recipe, "a", 0, ""),
                    &ins,
                    &mem,
                    &[],
                    &(DATA..DATA + bits as u64 / 8).collect::<Vec<_>>(),
                )?;
                let stored = t.bytes(bits, v);
                for &(addr, before) in &mem {
                    let i = addr.wrapping_sub(DATA) as usize;
                    let want = stored.get(i).copied().unwrap_or(before);
                    expect(format!("storing {v:#x}, the byte at {addr:#x}"), out.byte(addr), want as u64)?;
                }
                kept(&out, &ins, &[])?;
            }
        }
        "jump" | "branch_zero" => {
            let mark = |k| t.fill(t.recipe("const").unwrap_or(""), "a", k, "");
            let skip = |to| t.fill(t.recipe("jump").unwrap_or(""), "a", 0, to);
            let site = t.fill(recipe, "a", 0, "taken");
            let (ahead, back) = reach(narrow, instructions(&site));
            let forward = site.clone() + &mark(1) + &skip("end");
            let mut programs =
                vec![forward.clone() + &pad(t, ahead.saturating_sub(instructions(&forward)))? + "taken:\n" + &mark(2)];
            if narrow.is_some() {
                let between = mark(2) + &skip("end");
                let pads = pad(t, back.saturating_sub(instructions(&between)))?;
                programs.push(skip("site") + "taken:\n" + &between + &pads + "site:\n" + &site + &mark(1));
            }
            for (program, a) in
                programs.iter().flat_map(|p| [0, 1, m.mask(u64::MAX), 1 << (t.word_bits - 1)].map(|a| (p, a)))
            {
                let ins = inputs(a, 0x22);
                let out = run(runner, program, &ins, &[], &[], &[])?;
                let want = if base == "jump" || a == 0 { 2 } else { 1 };
                expect(format!("a = {a:#x}, the path taken"), out.registers["a"], want)?;
                kept(&out, &ins, &["a"])?;
            }
        }
        "call" | "return" => {
            let call = t.fill(if base == "call" { recipe } else { t.recipe("call").unwrap_or("") }, "a", 0, "f");
            let skip = |to| t.fill(t.recipe("jump").unwrap_or(""), "a", 0, to);
            let body = t.fill(t.recipe("const").unwrap_or(""), "a", 7, "")
                + &t.fill(t.recipe("return").unwrap_or(""), "a", 0, "");
            let (ahead, back) = reach(narrow, instructions(&call));
            let forward = call.clone() + &skip("end");
            let mut programs =
                vec![forward.clone() + &pad(t, ahead.saturating_sub(instructions(&forward)))? + "f:\n" + &body];
            if narrow.is_some() {
                let pads = pad(t, back.saturating_sub(instructions(&body)))?;
                programs.push(skip("site") + "f:\n" + &body + &pads + "site:\n" + &call);
            }
            for program in programs {
                let ins = inputs(0x11, 0x22);
                let out = run(runner, &program, &ins, &[], &[], &[])?;
                expect("calling and returning".into(), out.registers["a"], 7)?;
                kept(&out, &ins, &["a", "link"])?;
            }
        }
        "halt" => {
            let ins = inputs(0x11, 0x22);
            let out = runner.run(&(String::from("here:\n") + &t.fill(recipe, "a", 0, "here")), &ins, &[])?;
            if !out.halted {
                return Err("did not jump to itself".into());
            }
            if !out.reads.is_empty() || !out.writes.is_empty() {
                return Err("read or wrote memory".into());
            }
            kept(&out, &ins, &[])?;
        }
        // They return through the ISA's own state, which only a device that
        // interrupts reaches: programs on systems check them.
        "interrupt_start" | "interrupt_enter" | "interrupt_exit" | "interrupts_on" => {}
        _ => return Err("is not a recipe OSA knows".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reach_of_a_long_recipe() {
        assert_eq!(reach(Some(9), 1), (255, 256));
        assert_eq!(reach(Some(2), 5), (1, 0));
        assert_eq!(reach(None, 3), (0, 0));
    }

    /// Padding is exact even when no filler is one instruction, so a near
    /// recipe is tried at its furthest reach.
    #[test]
    fn padding_is_exact() {
        let registers = &[("sp", "sp"), ("link", "lr"), ("a", "A"), ("b", "B"), ("t", "T"), ("u", "U")];
        let recipes = &[("const", "{a} = {k}\nNOP"), ("frame", "{a} = SP\n{a} += {k}\nNOP")];
        let t = Target { word_bits: 16, big_endian: false, registers, recipes };
        for n in [0, 2, 3, 4, 5, 7] {
            assert_eq!(pad(&t, n).map(|p| instructions(&p)), Ok(n));
        }
        assert_eq!(pad(&t, 1), Err("cannot make exactly 1 instructions that change only t".into()));
    }
}
