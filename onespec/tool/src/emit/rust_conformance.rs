//! The `conformance` module: checks any `Sim` against `Reference`.

use super::rust::{exact_uint, header, ident, pascal};
use crate::spec::{Endian, Field, Isa, mask};
use std::fmt::Write;

pub fn emit(isa: &Isa) -> Result<String, String> {
    super::rust::check_names(isa)?;
    let mut o = header(&isa.name, "conformance: checks a simulator against the reference.");
    o += &TEMPLATE.replace("DIGITS", &(isa.address_bits.div_ceil(4) + 2).to_string());
    corpus(isa, &mut o)?;
    Ok(o)
}

/// The corpus: `run_corpus`, the instructions it tries, and the register
/// states it tries them from.
fn corpus(isa: &Isa, o: &mut String) -> Result<(), String> {
    let order = match isa.endian {
        Endian::Little => "to_le_bytes",
        Endian::Big => "to_be_bytes",
    };
    // The case's instruction sits at `at`, inside a byte pattern that loads see.
    let size = 256.min(1u64 << isa.address_bits.min(63));
    let at = size / 2;
    *o += CORPUS.replace("SIZE", &size.to_string()).replace("AT", &at.to_string()).replace("ORDER", order).as_str();
    *o += "\n/// Every instruction with every combination of edge-case operands.\nfn instructions() -> Vec<Insn> {\n";
    *o += "    let mut out = Vec::new();\n";
    for i in &isa.insns {
        let f = isa.format(&i.format).unwrap();
        let ops: Vec<&Field> = f.operands().collect();
        for (depth, x) in ops.iter().enumerate() {
            let values: Vec<String> = candidates(isa, x).iter().map(|v| format!("{v:#x}")).collect();
            writeln!(o, "{}for {} in [{}] {{", "    ".repeat(depth + 1), ident(&x.name), values.join(", ")).unwrap();
        }
        let pad = "    ".repeat(ops.len() + 1);
        let names: Vec<String> = ops.iter().map(|x| ident(&x.name)).collect();
        let build =
            if ops.is_empty() { pascal(&i.name) } else { format!("{} {{ {} }}", pascal(&i.name), names.join(", ")) };
        writeln!(o, "{pad}out.push(Insn::{build});").unwrap();
        for depth in (0..ops.len()).rev() {
            writeln!(o, "{}}}", "    ".repeat(depth + 1)).unwrap();
        }
    }
    *o += "    out\n}\n\n/// Register states to start from: each register cycles through edge-case values.\n";
    *o += "fn states() -> Vec<Machine> {\n    (0..5)\n        .map(|k| {\n            let mut m = Machine::new();\n";
    for r in &isa.regfiles {
        let w = r.width;
        let v = [0, 1, mask(w - 1), 1 << (w - 1), mask(w)].map(|v| format!("{v:#x}"));
        let ty = exact_uint(w, "registers")?;
        writeln!(o, "            let values: [{ty}; 5] = [{}];", v.join(", ")).unwrap();
        writeln!(
            o,
            "            for i in 0..{} {{\n                m.set_{}(i, values[(i + k) % 5]);\n            }}",
            r.count, r.name
        )
        .unwrap();
    }
    if !isa.state.is_empty() {
        let w = isa.word_bits;
        let v = [0, 1, mask(w - 1), 1 << (w - 1), mask(w)].map(|v| format!("{v:#x}"));
        writeln!(o, "            let values: [{}; 5] = [{}];", exact_uint(w, "words")?, v.join(", ")).unwrap();
        let state: Vec<String> = isa.state.iter().map(|r| format!("&mut m.{}", ident(&r.name))).collect();
        writeln!(o, "            for (i, r) in [{}].into_iter().enumerate() {{", state.join(", ")).unwrap();
        *o += "                *r = values[(i + k) % 5];\n            }\n";
    }
    *o += "            m\n        })\n        .collect()\n}\n";
    Ok(())
}

/// Edge-case values for an operand: register numbers 0, 1, and the last;
/// immediates 0, 1, the largest, and for signed ones also the smallest and -1.
fn candidates(isa: &Isa, x: &Field) -> Vec<u64> {
    let mut v = match &x.regfile {
        Some(file) => {
            let count = isa.regfiles.iter().find(|r| &r.name == file).unwrap().count as u64;
            [0, 1, count - 1].into_iter().filter(|&i| i < count).collect()
        }
        None if x.signed => vec![0, 1, mask(x.width - 1), 1 << (x.width - 1), mask(x.width)],
        None => vec![0, 1, mask(x.width)],
    };
    v.sort();
    v.dedup();
    v
}

/// SIZE, AT, and ORDER are filled in.
const CORPUS: &str = r#"
/// Every corpus case: each instruction with edge-case operands, at AT
/// in memory holding a byte pattern, from several register states. Each
/// is (its name, memory, the state to start from).
pub fn cases() -> Vec<(String, Vec<u8>, Machine)> {
    let states = states();
    let mut out = Vec::new();
    for insn in instructions() {
        let mut memory: Vec<u8> = (0..SIZE).map(|i| (i * 37 + 11) as u8).collect();
        let bits = insn.encode().ORDER();
        memory[AT..AT + bits.len()].copy_from_slice(&bits);
        for (n, state) in states.iter().enumerate() {
            let mut state = state.clone();
            state.pc = AT as _;
            out.push((format!("from state {n}"), memory.clone(), state));
        }
    }
    out
}

/// Runs every corpus case on the reference and on `candidate`, one step
/// each. Returns the cases run.
pub fn run_corpus(candidate: &mut dyn Sim) -> Result<usize, Divergence> {
    let mut reference = Reference::new();
    let cases = cases();
    for (name, memory, state) in &cases {
        for sim in [&mut reference as &mut dyn Sim, candidate] {
            sim.load(memory);
            sim.set_state(state);
        }
        step_both(&mut reference, candidate, name.clone())?;
    }
    Ok(cases.len())
}
"#;

/// DIGITS (hex digits of an address, with `0x`) is filled in.
const TEMPLATE: &str = r#"use crate::machine::fetch;
use crate::{Insn, Machine, Reference, Sim};
use alloc::{format, string::String, vec, vec::Vec};
use core::fmt;

/// Where a simulator first disagreed with the reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divergence {
    /// What was being run when they disagreed, e.g. `step 17`.
    pub case: String,
    /// The instruction just executed, as assembly.
    pub insn: String,
    /// One line per difference: `what: reference vs candidate`.
    pub differences: Vec<String>,
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}: {}", self.case, self.insn)?;
        self.differences.iter().try_for_each(|d| write!(f, "\n  {d}"))
    }
}

/// Runs `program` on the reference and on `candidate` side by side,
/// comparing after every step, until it halts (an instruction jumps to
/// itself), faults, or `max_steps` steps pass. Returns the steps run.
pub fn run_program(candidate: &mut dyn Sim, program: &[u8], max_steps: u64) -> Result<u64, Divergence> {
    let mut reference = Reference::new();
    reference.load(program);
    candidate.load(program);
    let differences = compare(&mut reference, candidate);
    if !differences.is_empty() {
        return Err(Divergence { case: "after loading".into(), insn: String::new(), differences });
    }
    for step in 1..=max_steps {
        let pc = reference.state().pc;
        let (halted, _) = step_both(&mut reference, candidate, format!("step {step}"))?;
        if halted || reference.state().pc == pc {
            return Ok(step);
        }
    }
    Ok(max_steps)
}

/// Steps both simulators once and compares them, and what the step wrote,
/// in order. Returns whether the reference faulted, and the instruction
/// executed.
fn step_both(reference: &mut Reference, candidate: &mut dyn Sim, case: String) -> Result<(bool, String), Divergence> {
    let pc = reference.state().pc;
    let bits = fetch(pc, &mut reference.memory);
    let insn = Insn::decode(bits).map_or(format!("{bits:#x} (not an instruction)"), |i| format!("{i}"));
    let (want, got) = (reference.step(), candidate.step());
    if want != got {
        let differences = vec![format!("result: {want:?} vs {got:?}")];
        return Err(Divergence { case, insn, differences });
    }
    let mut differences = compare(reference, candidate);
    let (wrote, candidate_wrote) = (reference.writes(), candidate.writes());
    if wrote != candidate_wrote {
        differences.push(format!("writes: {} vs {}", writes(&wrote), writes(&candidate_wrote)));
    }
    if !differences.is_empty() {
        return Err(Divergence { case, insn, differences });
    }
    Ok((want.is_err(), insn))
}

/// Writes as `[mem[0x..]=0x.., ...]`.
fn writes(list: &[(impl fmt::LowerHex, u8)]) -> String {
    let all: Vec<String> = list.iter().map(|(a, v)| format!("mem[{a:#0DIGITSx}]={v:#04x}")).collect();
    format!("[{}]", all.join(", "))
}

/// Compares registers, `pc`, and every byte the reference has in memory.
/// Returns the differences.
fn compare(reference: &mut Reference, candidate: &mut dyn Sim) -> Vec<String> {
    let mut differences = reference.state().diff(&candidate.state());
    for (&addr, &want) in &reference.memory.0 {
        let got = candidate.read(addr);
        if got != want {
            differences.push(format!("mem[{addr:#0DIGITSx}]: {want:#04x} vs {got:#04x}"));
        }
    }
    differences
}
"#;
