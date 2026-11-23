//! Assembles an Iota program and traces it: a listing first, then every
//! step with what it changed. Usage: `trace <program.s> [max steps]`.
//!
//! Uses the generated `iota` crate as a library: the assembler, the
//! disassembler (`Display` for `Insn`), and the reference simulator, with
//! `Machine::diff` to find what each step changed.

use iota::{Insn, Reference, Sim};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("usage: trace <program.s> [max steps]");
    let max_steps: u64 = args.get(2).map_or(100, |n| n.parse().expect("max steps must be a number"));
    let source = std::fs::read_to_string(path).expect("cannot read the program");
    let program = iota::asm::assemble(&source).unwrap_or_else(|(line, e)| panic!("{path}:{line}: {e:?}"));

    println!("Listing:");
    for (i, word) in program.chunks(2).enumerate() {
        let bits = u16::from_le_bytes([word[0], word[1]]);
        println!("  {:04x}  {bits:04x}  {}", i * 2, text(bits));
    }

    println!("\nTrace:");
    let mut sim = Reference::new();
    sim.load(&program);
    for step in 1..=max_steps {
        let (before, memory) = (sim.state(), sim.memory.clone());
        let insn = text(iota::machine::fetch(before.pc, &mut sim.memory));
        if let Err(fault) = sim.step() {
            println!("  fault: {fault:?}");
            return;
        }
        let after = sim.state();
        let mut changes: Vec<String> = before
            .diff(&after)
            .into_iter()
            .filter(|d| !d.starts_with("pc:"))
            .map(|d| d.replace(" vs ", " -> "))
            .collect();
        for (addr, value) in &sim.memory.0 {
            if memory.0.get(addr) != Some(value) {
                changes.push(format!("mem[{addr:#06x}] = {value:#04x}"));
            }
        }
        let line = format!("  {step:>4}  {:04x}  {insn:<20}  {}", before.pc, changes.join(", "));
        println!("{}", line.trim_end());
        if after.pc == before.pc {
            println!("  halted: the instruction at {:04x} jumps to itself", after.pc);
            return;
        }
    }
}

fn text(bits: u16) -> String {
    Insn::decode(bits).map_or("(not an instruction)".to_string(), |insn| insn.to_string())
}
