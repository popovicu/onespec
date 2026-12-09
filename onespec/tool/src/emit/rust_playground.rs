//! A playground for an ISA or a system: a library that assembles a program
//! (or compiles it from OSA), runs it, and reports how it ended, with
//! functions a browser calls through WebAssembly.

use super::rust::header;
use super::rust_cli::{Outputs, report_helpers, system_outputs};
use crate::spec::Isa;
use crate::system::System;

pub fn emit(isa: &Isa) -> Result<String, String> {
    Ok(playground(&isa.name, isa, &format!("{}::Reference", isa.name), &Default::default(), "", "", true))
}

pub fn emit_system(system: &System) -> Result<String, String> {
    let isa = system.isa.as_ref().expect("checked systems carry their ISA");
    let (outputs, imports) = system_outputs(system);
    let symbols = super::symbols::emit(system)?;
    // A system's devices are beyond the interpreter.
    Ok(playground(&system.name, isa, &format!("{}::System", system.name), &outputs, &symbols, &imports, false))
}

/// With `interpreted`, an OSA program's report ends with what OSA's
/// interpreter says `main` returns.
fn playground(
    of: &str,
    isa: &Isa,
    sim: &str,
    outputs: &Outputs,
    symbols: &str,
    imports: &str,
    interpreted: bool,
) -> String {
    let mut o = header(of, "playground: runs a program, in assembly or OSA, and reports how it ended.");
    o += imports;
    o += &format!("use {}::{{Machine, Sim}};\n\n", isa.name);
    o += &report_helpers(isa, sim, outputs);
    o += &format!("\n/// The symbols programs may use.\nconst SYMBOLS: &str = {symbols:?};\n");
    o += &format!(
        "\n/// Whether an OSA program's report says what the interpreter makes of it.\nconst INTERPRETED: bool = {interpreted};\n"
    );
    o += &PLAYGROUND.replace("ISA", &isa.name);
    o += &if isa.osa.is_some() { OSA.replace("ISA", &isa.name) } else { NO_OSA.to_string() };
    o
}

/// ISA is filled in.
const PLAYGROUND: &str = r#"
/// What the playground does with a program.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Assemble and run it.
    Assembly,
    /// Compile it from OSA, then run it.
    Osa,
    /// Compile it from OSA, and show the assembly.
    OsaAssembly,
}

/// At most this many changes of level outputs are reported.
const MAX_CHANGES: usize = 10_000;

/// Runs `source` as `mode` says, and reports how it ended: the registers,
/// the bytes written to each device register, each level output, the
/// program's size, as `program = N bytes`, and when each level output
/// changed, as `NAME = VALUE at step N`.
pub fn report(mode: Mode, source: &str) -> String {
    let asm = match mode {
        Mode::Assembly => format!("{SYMBOLS}{source}"),
        _ => match compile(source) {
            Ok(asm) if mode == Mode::OsaAssembly => return asm,
            Ok(asm) => asm,
            Err(e) => return e,
        },
    };
    let program = match ISA::asm::assemble(&asm) {
        Ok(program) => program,
        Err((line, e)) if mode == Mode::Assembly => return format!("line {}: {e:?}", line - SYMBOLS.lines().count()),
        Err((line, e)) => return format!("the compiled program does not assemble: {e:?} at line {line}"),
    };
    let mut sim = Simulator::default();
    sim.load(&program);
    if let Some(at) = (0..program.len()).find(|&i| sim.read(i as _) != program[i]) {
        return format!("the program is {} bytes, but memory did not keep the byte at {at:#x}", program.len());
    }
    let mut out = String::new();
    let mut steps = 0;
    let mut log = Log::new();
    let (mut shown, mut changes, mut changed) = (levels(&sim), String::new(), 0);
    out += &loop {
        if steps == 10_000_000 {
            break format!("gave up after {steps} steps\n");
        }
        let pc = sim.state().pc;
        if let Err(fault) = sim.step() {
            break format!("fault after {steps} steps: {fault:?}\n");
        }
        steps += 1;
        log_writes(&mut log, &sim);
        let now = levels(&sim);
        for ((name, old), (_, new)) in shown.iter().zip(&now) {
            if old != new {
                if changed < MAX_CHANGES {
                    changes += &format!("{name} = {new:#x} at step {steps}\n");
                }
                changed += 1;
            }
        }
        shown = now;
        if sim.state().pc == pc {
            break format!("halted after {steps} steps\n");
        }
    };
    for (names, value) in registers(&sim.state()) {
        out += &format!("{:>12} = {value:#x} ({value})\n", names.join(" "));
    }
    for (name, bytes) in &log {
        out += &format!("{name:>12} = {}\n", text(bytes));
    }
    for (name, value) in levels(&sim) {
        out += &format!("{name:>12} = {value:#x} ({value})\n");
    }
    out += &format!("program = {} bytes\n", program.len());
    out += &changes;
    if changed > MAX_CHANGES {
        out += &format!("and {} more changes\n", changed - MAX_CHANGES);
    }
    if mode == Mode::Osa && INTERPRETED {
        out += &match interpret(source) {
            Ok(value) => format!("OSA's interpreter says main returns {value:#x} ({value})\n"),
            Err(e) => format!("OSA's interpreter: {e}\n"),
        };
    }
    out
}

/// Room for `len` bytes, for the browser to write a program into.
#[unsafe(no_mangle)]
pub extern "C" fn playground_alloc(len: usize) -> *mut u8 {
    Box::leak(vec![0u8; len].into_boxed_slice()).as_mut_ptr()
}

/// Takes the `len` bytes at `ptr` as a program, with `mode` 0 (assembly),
/// 1 (OSA), or 2 (OSA's assembly), and returns the report: its length in
/// four bytes, little-endian, then its text. Free it with `playground_free`.
///
/// # Safety
///
/// `ptr` and `len` come from `playground_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn playground_run(mode: u32, ptr: *mut u8, len: usize) -> *mut u8 {
    let bytes = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) };
    let mode = [Mode::Assembly, Mode::Osa, Mode::OsaAssembly][mode.min(2) as usize];
    let text = match std::str::from_utf8(&bytes) {
        Ok(source) => report(mode, source),
        Err(_) => "the program is not UTF-8".to_string(),
    };
    let mut out = (text.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(text.as_bytes());
    Box::leak(out.into_boxed_slice()).as_mut_ptr()
}

/// Frees a report from `playground_run`.
///
/// # Safety
///
/// `ptr` comes from `playground_run`, and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn playground_free(ptr: *mut u8) {
    let len = u32::from_le_bytes(unsafe { [*ptr, *ptr.add(1), *ptr.add(2), *ptr.add(3)] }) as usize + 4;
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
}
"#;

/// For ISAs with an `osa` section. ISA is filled in.
const OSA: &str = r#"
fn osa() -> Result<(onespec_osa::target::Target<'static>, std::collections::BTreeMap<String, u64>, u64), String> {
    let target = onespec_osa::target::Target {
        word_bits: ISA::osa::WORD_BITS,
        big_endian: ISA::osa::BIG_ENDIAN,
        registers: &ISA::osa::REGISTERS,
        recipes: ISA::osa::RECIPES,
    };
    let symbols = onespec_osa::driver::symbols(SYMBOLS)?;
    let top = onespec_osa::driver::value(env!("OSA_STACK_TOP"), &symbols)?;
    Ok((target, symbols, top))
}

/// The program, after OSA's arithmetic library, as sources.
fn sources(program: &str) -> [onespec_osa::driver::Source<'_>; 2] {
    use onespec_osa::driver::Source;
    [Source { name: "arith.osa", text: onespec_osa::ARITH }, Source { name: "program", text: program }]
}

fn compile(program: &str) -> Result<String, String> {
    let (target, symbols, top) = osa()?;
    onespec_osa::driver::compile(&sources(program), &symbols, &target, top)
}

fn interpret(program: &str) -> Result<u64, String> {
    let (target, symbols, top) = osa()?;
    let size = |asm: &str| ISA::asm::assemble(asm).map(|b| b.len() as u64).map_err(|(_, e)| format!("{e:?}"));
    onespec_osa::driver::interpret(&sources(program), &symbols, &target, top, &size)
}
"#;

const NO_OSA: &str = r#"
fn compile(_: &str) -> Result<String, String> {
    Err("this ISA's spec has no osa section, so OSA cannot compile for it".into())
}

fn interpret(_: &str) -> Result<u64, String> {
    compile("").map(|_| 0)
}
"#;
