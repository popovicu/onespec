//! `<isa>_corpus <cases>`: writes the conformance corpus to the file
//! `cases`, for a testbench to run, and prints what the reference ends each
//! case with: `pc`, every register, and every byte of memory that changed.

use super::rust::header;
use super::rust_cli::report_helpers;
use crate::spec::Isa;

pub fn emit(isa: &Isa) -> Result<String, String> {
    let mut o = header(&isa.name, "corpus: the conformance cases, and the reference's outcomes.");
    o += "#![allow(dead_code)]\n\n";
    o += &format!("use {}::{{Machine, Reference, Sim}};\nuse std::fmt::Write;\n\n", isa.name);
    o += &report_helpers(isa, &format!("{}::Reference", isa.name), &Default::default());
    o += &MAIN.replace("ISA", &isa.name);
    Ok(o)
}

/// ISA is filled in.
const MAIN: &str = r#"
fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: corpus <cases>: writes the cases, prints the reference's outcomes");
        return std::process::ExitCode::from(2);
    };
    let (mut cases, mut outcomes) = (String::new(), String::new());
    for (k, (name, memory, state)) in ISA::conformance::cases().iter().enumerate() {
        // A case: its name, memory in hex, every register, then pc.
        let label = format!("{k} {name}");
        write!(cases, "case {label}\nmem ").unwrap();
        memory.iter().for_each(|b| write!(cases, "{b:02x}").unwrap());
        cases += "\n";
        for (_, value) in registers(state).iter().skip(1) {
            writeln!(cases, "reg {value:#x}").unwrap();
        }
        writeln!(cases, "pc {:#x}\nrun", state.pc).unwrap();
        let mut sim = Reference::new();
        sim.load(memory);
        sim.set_state(state);
        let faulted = sim.step().is_err();
        outcomes += &outcome(&label, faulted, &sim.state(), memory, &sim.memory.0);
    }
    if let Err(e) = std::fs::write(&path, cases) {
        eprintln!("cannot write {path}: {e}");
        return std::process::ExitCode::FAILURE;
    }
    print!("{outcomes}");
    std::process::ExitCode::SUCCESS
}

/// `<label>: pc=... <register>=... mem[<addr>]=...`, or `<label>: fault`.
fn outcome<A: Copy + Into<u64>>(
    label: &str,
    faulted: bool,
    m: &Machine,
    before: &[u8],
    memory: &std::collections::BTreeMap<A, u8>,
) -> String {
    if faulted {
        return format!("{label}: fault\n");
    }
    let mut line = format!("{label}:");
    for (names, value) in registers(m) {
        write!(line, " {}={value:#x}", names[0]).unwrap();
    }
    for (&addr, &byte) in memory {
        let addr: u64 = addr.into();
        if before.get(addr as usize).copied().unwrap_or(0) != byte {
            write!(line, " mem[{addr:#x}]={byte:#x}").unwrap();
        }
    }
    line + "\n"
}
"#;
