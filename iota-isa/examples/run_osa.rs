//! Compiles an OSA program for Iota, assembles it, and runs it, all in
//! this process: the compiler, the assembler, and the simulator are
//! libraries. Usage: `run_osa <program.osa>`.

use iota::{Reference, Sim};
use onespec_osa::driver::{Source, compile};
use onespec_osa::target::Target;
use std::collections::BTreeMap;

fn main() {
    let path = std::env::args().nth(1).expect("usage: run_osa <program.osa>");
    let text = std::fs::read_to_string(&path).expect("cannot read the program");

    // OSA to assembly, as Iota's spec says how.
    let target = Target {
        word_bits: iota::osa::WORD_BITS,
        big_endian: iota::osa::BIG_ENDIAN,
        registers: &iota::osa::REGISTERS,
        recipes: iota::osa::RECIPES,
    };
    let source = Source { name: &path, text: &text };
    let asm = compile(&[source], &BTreeMap::new(), &target, 0).unwrap_or_else(|e| panic!("{e}"));

    // Assembly to machine code.
    let program = iota::asm::assemble(&asm).unwrap_or_else(|(line, e)| panic!("line {line}: {e:?}"));

    // Machine code, run until an instruction jumps to itself.
    let mut sim = Reference::new();
    sim.load(&program);
    loop {
        let pc = sim.state().pc;
        sim.step().expect("not an instruction");
        if sim.state().pc == pc {
            break;
        }
    }
    let result = iota::osa::register(&sim.state(), "a");
    println!("{} bytes; main returned {result}", program.len());
}
