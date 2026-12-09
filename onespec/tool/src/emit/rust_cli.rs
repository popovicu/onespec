//! Command-line programs for an ISA: the assembler and the simulator.

use super::rust::{header, ident};
use super::rust_disasm::register_names;
use crate::spec::Isa;
use crate::system::System;
use std::fmt::Write;

/// `<isa>_asm <in.s>... <out.bin>`
pub fn emit_asm(isa: &Isa) -> Result<String, String> {
    let mut o = header(&isa.name, "assembler: `asm <in.s>... <out.bin>`; the inputs make one program.");
    writeln!(o, "use {}::asm::assemble;\n", isa.name).unwrap();
    o += r#"fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: asm <in.s>... <out.bin>: assembles the inputs, in order, as one program";
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{usage}");
        return std::process::ExitCode::SUCCESS;
    }
    let Some((output, inputs)) = args.split_last().filter(|(_, inputs)| !inputs.is_empty()) else {
        eprintln!("{usage}");
        return std::process::ExitCode::FAILURE;
    };
    // One program from all inputs, in order; remember the line each starts at.
    let (mut source, mut starts) = (String::new(), Vec::new());
    for input in inputs {
        starts.push((source.lines().count() + 1, input));
        source += &std::fs::read_to_string(input).expect("cannot read an input");
        if !source.ends_with('\n') {
            source.push('\n');
        }
    }
    match assemble(&source) {
        Ok(bytes) => {
            std::fs::write(output, bytes).expect("cannot write the output");
            std::process::ExitCode::SUCCESS
        }
        Err((line, error)) => {
            let (start, input) = starts.iter().rev().find(|(start, _)| *start <= line).unwrap();
            eprintln!("{input}:{}: {error:?}", line - start + 1);
            std::process::ExitCode::FAILURE
        }
    }
}
"#;
    Ok(o)
}

/// `<isa>_sim <program.bin> [--max-steps N] [--expect NAME=VALUE]...`
pub fn emit_sim(isa: &Isa) -> Result<String, String> {
    Ok(sim_main(&isa.name, isa, &format!("{}::Reference", isa.name), &Outputs::default()))
}

/// `<system>_sim`: like the ISA's, on the whole system, also printing the
/// bytes written to each device register, and each level output, and
/// taking `--expect-writes DEVICE.REGISTER=FILE`.
pub fn emit_system_sim(system: &System) -> Result<String, String> {
    let isa = system.isa.as_ref().expect("checked systems carry their ISA");
    let (outputs, imports) = system_outputs(system);
    let sim = sim_main(&system.name, isa, &format!("{}::System", system.name), &outputs);
    Ok(sim.replacen("use ", &format!("{imports}use "), 1))
}

/// What a system's report shows, and the imports of the contracts'
/// traits that the level accessors need.
pub fn system_outputs(system: &System) -> (Outputs, String) {
    let (mut outputs, mut traits) = (Outputs::default(), Vec::new());
    for p in &system.devices {
        for (name, offset) in &p.contract().consts {
            outputs.registers.push((format!("{}.{name}", p.name), p.base + offset));
        }
        for port in p.contract().ports.iter().filter(|port| !port.input) {
            outputs.levels.push((
                format!("{}.{}", p.name, port.name),
                format!("devices.{}.{}()", ident(&p.name), ident(&port.name)),
            ));
            traits.push(p.rust_paths().1);
        }
    }
    traits.sort();
    traits.dedup();
    // The contracts' traits, so that the level accessors can be called.
    let mut imports = String::new();
    for t in &traits {
        writeln!(imports, "use {t} as _;").unwrap();
    }
    (outputs, imports)
}

/// What a system's report shows: each device register as (name,
/// address), whose writes it collects, and each level output as (name,
/// accessor path).
#[derive(Default)]
pub struct Outputs {
    pub registers: Vec<(String, u64)>,
    pub levels: Vec<(String, String)>,
}

/// A simulator binary for `of`, running `sim`, a `Sim` of `isa`.
fn sim_main(of: &str, isa: &Isa, sim: &str, outputs: &Outputs) -> String {
    let mut o = header(of, "simulator: runs a program and prints the final state.");
    writeln!(o, "use {}::{{Machine, Sim}};\n", isa.name).unwrap();
    o += &report_helpers(isa, sim, outputs);
    let writes_usage = if outputs.registers.is_empty() { "" } else { " [--expect-writes DEVICE.REGISTER=FILE]..." };
    o += &SIM.replace("WRITES_USAGE", writes_usage);
    o
}

/// `Simulator`, and how to list its registers and outputs, and collect
/// and show what is written to device registers: what a simulator's
/// report is made of.
pub fn report_helpers(isa: &Isa, sim: &str, outputs: &Outputs) -> String {
    let mut o = format!("type Simulator = {sim};\n\n");
    o += "/// Every register as (names it can be called by, value).\n";
    o += "fn registers(m: &Machine) -> Vec<(Vec<String>, u64)> {\n    let mut out = vec![(vec![\"pc\".to_string()], m.pc as u64)];\n";
    for r in &isa.regfiles {
        for (i, alias) in register_names(r).into_iter().enumerate() {
            let canonical = format!("{}{i}", r.name);
            let names = if alias == canonical { format!("{canonical:?}") } else { format!("{canonical:?}, {alias:?}") };
            writeln!(
                o,
                "    out.push((vec![{names}].into_iter().map(String::from).collect(), m.{}[{i}] as u64));",
                ident(&r.name)
            )
            .unwrap();
        }
    }
    for r in &isa.state {
        writeln!(o, "    out.push((vec![{:?}.to_string()], m.{} as u64));", r.name, ident(&r.name)).unwrap();
    }
    o += "    out\n}\n\n/// Each device register, by name, at its address.\nconst DEVICE_REGISTERS: &[(&str, u64)] = &[\n";
    for (name, addr) in &outputs.registers {
        writeln!(o, "    ({name:?}, {addr:#x}),").unwrap();
    }
    o += "];\n\n/// Every level output as (name, its value now).\n#[allow(clippy::unnecessary_cast, unused_variables)]\n";
    o += "fn levels(sim: &Simulator) -> Vec<(&'static str, u64)> {\n    vec![\n";
    for (name, path) in &outputs.levels {
        writeln!(o, "        ({name:?}, sim.{path} as u64),").unwrap();
    }
    o += "    ]\n}\n";
    o += r#"
/// The bytes written to each device register, by name.
type Log = std::collections::BTreeMap<&'static str, Vec<u8>>;

/// Adds the last step's writes to device registers to `log`.
#[allow(clippy::unnecessary_cast)]
fn log_writes(log: &mut Log, sim: &Simulator) {
    for (addr, value) in sim.writes() {
        for (name, at) in DEVICE_REGISTERS {
            if *at == addr as u64 {
                log.entry(name).or_default().push(value);
            }
        }
    }
}

/// Bytes as quoted text: as UTF-8 when they are, else with each byte
/// outside printable ASCII as \xNN, so no byte is lost.
fn text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => format!("{text:?}"),
        Err(_) => format!("\"{}\"", bytes.escape_ascii()),
    }
}
"#;
    o
}

/// The simulator's fixed part.
const SIM: &str = r#"
fn number(text: &str) -> Option<u64> {
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// Prints how to run the simulator: to stdout when asked for, or after
/// `error` to stderr.
fn usage(error: &str) -> std::process::ExitCode {
    let name = std::env::args().next().unwrap_or_default();
    let name = std::path::Path::new(&name).file_name().map_or("sim".into(), |n| n.to_string_lossy().into_owned());
    let usage = format!("usage: {name} <program.bin> [--max-steps N] [--trace] [--expect NAME=VALUE]...WRITES_USAGE");
    if error.is_empty() {
        println!("{usage}");
        return std::process::ExitCode::SUCCESS;
    }
    eprintln!("{error}\n{usage}");
    std::process::ExitCode::from(2)
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut max_steps, mut expects, mut writes_expects, mut program) = (10_000_000u64, Vec::new(), Vec::new(), None);
    let mut trace = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = |what: &str| rest.next().cloned().ok_or(format!("{arg} needs {what}"));
        let parsed = match arg.as_str() {
            "-h" | "--help" => return usage(""),
            "--max-steps" => value("a number").and_then(|n| number(&n).ok_or(format!("{n} is not a number"))).map(|n| max_steps = n),
            "--expect" => value("NAME=VALUE").map(|e| expects.push(e)),
            "--expect-writes" => value("NAME=FILE").map(|e| writes_expects.push(e)),
            "--trace" => {
                trace = true;
                Ok(())
            }
            option if option.starts_with("--") => Err(format!("unknown option {option}")),
            path if program.is_some() => Err(format!("more than one program: {path}")),
            path => {
                program = Some(path.to_string());
                Ok(())
            }
        };
        if let Err(error) = parsed {
            return usage(&error);
        }
    }
    let Some(path) = program else { return usage("no program given") };
    let program = match std::fs::read(&path) {
        Ok(program) => program,
        Err(e) => return usage(&format!("cannot read {path}: {e}")),
    };
    let mut sim = Simulator::default();
    sim.load(&program);
    // On a system, only memory keeps what is written to it.
    if let Some(at) = (0..program.len()).find(|&i| sim.read(i as _) != program[i]) {
        println!("the program is {} bytes, but memory did not keep the byte at {at:#x}", program.len());
        return std::process::ExitCode::FAILURE;
    }
    let mut ok = true;
    let mut steps = 0;
    let mut log = Log::new();
    // The level outputs as the trace last showed them.
    let mut shown = levels(&sim);
    let stop = loop {
        if steps == max_steps {
            ok = false;
            break format!("gave up after {steps} steps");
        }
        let pc = sim.state().pc;
        let before = registers(&sim.state());
        if let Err(fault) = sim.step() {
            ok = false;
            break format!("fault after {steps} steps: {fault:?}");
        }
        steps += 1;
        log_writes(&mut log, &sim);
        if trace {
            // The instruction's address, each register it changed, each
            // byte it wrote, in order, and each level output that changed.
            let mut line = format!("{pc:#x}");
            for ((names, old), (_, new)) in before.iter().zip(registers(&sim.state())).skip(1) {
                if *old != new {
                    line += &format!(" {}={new:#x}", names[0]);
                }
            }
            for (addr, value) in sim.writes() {
                line += &format!(" mem[{addr:#x}]={value:#x}");
            }
            let now = levels(&sim);
            for ((name, old), (_, new)) in shown.iter().zip(&now) {
                if old != new {
                    line += &format!(" {name}={new:#x}");
                }
            }
            shown = now;
            println!("{line}");
        }
        if sim.state().pc == pc {
            break format!("halted after {steps} steps: the instruction at {pc:#x} jumps to itself");
        }
    };
    println!("{stop}");
    let registers = registers(&sim.state());
    for (names, value) in &registers {
        println!("{:>12} = {value:#x} ({value})", names.join(" "));
    }
    for (name, bytes) in &log {
        println!("{name:>12} = {}", text(bytes));
    }
    let levels = levels(&sim);
    for (name, value) in &levels {
        println!("{name:>12} = {value:#x} ({value})");
    }
    if trace {
        // Each level output, as a testbench prints them.
        for (name, value) in &levels {
            println!("level {name}: {value:#x}");
        }
    }
    for expect in &writes_expects {
        let (name, path) = expect.split_once('=').expect("--expect-writes needs NAME=FILE");
        let want = std::fs::read(path).expect("cannot read the expected writes");
        if !DEVICE_REGISTERS.iter().any(|(n, _)| *n == name) {
            println!("no device register named {name}");
            ok = false;
            continue;
        }
        let got = log.get(name).map_or(&[][..], |bytes| &bytes[..]);
        if got != want {
            println!("expected {name} = {}, got {}", text(&want), text(got));
            ok = false;
        }
    }
    for expect in &expects {
        let (name, want) = expect.split_once('=').expect("--expect needs NAME=VALUE");
        let want = number(want).expect("--expect needs a number");
        match registers.iter().find(|(names, _)| names.iter().any(|n| n == name)) {
            Some((_, got)) if *got == want => {}
            Some((_, got)) => {
                println!("expected {name} = {want:#x}, got {got:#x}");
                ok = false;
            }
            None => {
                println!("no register named {name}");
                ok = false;
            }
        }
    }
    if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE }
}
"#;
