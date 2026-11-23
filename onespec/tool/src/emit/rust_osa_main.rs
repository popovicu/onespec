//! The OSA compiler for an ISA with an `osa` section: a thin command line
//! around `onespec_osa::driver`, with the ISA's target.

use super::rust::header;
use crate::spec::Isa;

pub fn emit(isa: &Isa) -> Result<String, String> {
    isa.osa.as_ref().ok_or("the spec has no osa section")?;
    let mut o = header(&isa.name, "OSA compiler.");
    o += &MAIN.replace("ISA", &isa.name);
    Ok(o)
}

/// ISA is filled in.
const MAIN: &str = r#"use ISA::osa;
use onespec_osa::driver::{self, Source};
use onespec_osa::target::Target;
use std::collections::BTreeMap;
use std::process::ExitCode;

const USAGE: &str = "usage: ISA_osa [--symbols FILE] [--stack-top EXPR] [--interpret] <in.osa>... <out>
Compiles the inputs, in order, as one program to assembly; with --interpret,
writes what main returns instead, as `REGISTER=VALUE`. The stack starts at
EXPR (default 0: the top of memory), which may use the symbols.";

fn main() -> ExitCode {
    let (mut symbols, mut stack_top, mut interpret, mut files) = (None, "0".to_string(), false, Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--symbols" | "--stack-top" => match args.next() {
                Some(v) if arg == "--symbols" => symbols = Some(v),
                Some(v) => stack_top = v,
                None => return usage(&format!("{arg} needs a value")),
            },
            "--interpret" => interpret = true,
            option if option.starts_with("--") => return usage(&format!("unknown option {option}")),
            _ => files.push(arg),
        }
    }
    let Some(out) = files.pop().filter(|_| !files.is_empty()) else { return usage("give the inputs and the output") };
    match run(symbols, &stack_top, interpret, &files).and_then(|text| {
        std::fs::write(&out, text).map_err(|e| format!("cannot write {out}: {e}"))
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn usage(error: &str) -> ExitCode {
    eprintln!("{error}\n{USAGE}");
    ExitCode::from(2)
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))
}

fn run(symbols: Option<String>, stack_top: &str, interpret: bool, files: &[String]) -> Result<String, String> {
    let target =
        Target { word_bits: osa::WORD_BITS, big_endian: osa::BIG_ENDIAN, registers: &osa::REGISTERS, recipes: osa::RECIPES };
    let symbols = match symbols {
        Some(path) => driver::symbols(&read(&path)?).map_err(|e| format!("{path}: {e}"))?,
        None => BTreeMap::new(),
    };
    let top = driver::value(stack_top, &symbols)?;
    let texts = files.iter().map(|f| read(f)).collect::<Result<Vec<_>, _>>()?;
    let sources: Vec<Source> = files.iter().zip(&texts).map(|(name, text)| Source { name, text }).collect();
    if interpret {
        let size = |asm: &str| match ISA::asm::assemble(asm) {
            Ok(bytes) => Ok(bytes.len() as u64),
            Err((line, e)) => Err(format!("the compiled program, line {line}: {e:?}")),
        };
        let value = driver::interpret(&sources, &symbols, &target, top, &size)?;
        return Ok(format!("{}={value}\n", target.register("a")));
    }
    driver::compile(&sources, &symbols, &target, top)
}
"#;
