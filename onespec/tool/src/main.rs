//! Command line entry point. Usage:
//!
//!   onespec check <spec.json> <out.json>
//!       Validates the spec written by the `onespec` macro and writes it
//!       back out in canonical form.
//!   onespec check-contract <contract.json> <out.json>
//!   onespec check-simple-device <device.json> <out.json>
//!       Validate an MMIO device's contract, or a simple MMIO device whole.
//!   onespec rust-contract <checked contract.json> <out.rs>
//!       Writes a contract's crate: its constants and the trait to implement.
//!   onespec rust-simple-logic <checked device.json> <out.rs>
//!       Writes a simple device's logic crate, implementing its contract.
//!   onespec check-system <system.json> <checked isa.json> <devices.json> <out.json>
//!       Validates a system on that ISA, its devices described by the
//!       system rule, and writes it out with the ISA and the devices.
//!   onespec rust-system-<module> <checked system.json> <out>
//!       Runs a system generator. Modules: lib, system.
//!   onespec symbols <checked system.json> <out.s>
//!       Writes the system's symbols as assembly definitions.
//!   onespec system-md <checked system.json> <out.md>
//!       Writes the system's reference document.
//!   onespec sv-flashed <checked system.json> <program.bin> <parts.json> <out.sv>
//!       Writes the system holding the program as one SystemVerilog file.
//!       parts.json: {"core": path, "devices": {instance: {"spec": path or
//!       null, "rtl": [path...]}}}.
//!   onespec <generator> <checked.json> <out>
//!       Runs a generator on a checked spec. Generators: highlight, md, rust-lib,
//!       rust-insn, rust-machine, rust-execute, rust-disasm, rust-asm, rust-sim,
//!       rust-conformance,
//!       rust-asm-main, rust-sim-main.

use onespec_lib::spec::{Format, Isa};
use onespec_lib::system::{Contract, Device, DeviceInfo, System};
use onespec_lib::{check, check_system, emit, sem};
use std::collections::BTreeMap;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(errors) => {
            for e in errors {
                eprintln!("error: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Vec<String>> {
    match args {
        [cmd, input, output] if cmd == "check" => {
            let isa = Isa::from_json(&read(input)?).map_err(|e| vec![e])?;
            check::check(&isa)?;
            let mut isa = isa;
            for i in &mut isa.insns {
                let body = sem::parse::parse(&i.semantics).expect("semantics were checked");
                let fields = &isa_format(&isa.formats, &i.format).fields;
                i.semantics_tree = Some(sem::json::body(&sem::json::Names { fields, state: &isa.state }, &body));
            }
            if let Some(i) = &mut isa.interrupt {
                let names = sem::json::Names { fields: &[], state: &isa.state };
                let when = sem::parse::parse_expr(&i.when).expect("the interrupt was checked");
                let then = sem::parse::parse(&i.then).expect("the interrupt was checked");
                i.when_tree = Some(sem::json::expr(&names, &when));
                i.then_tree = Some(sem::json::body(&names, &then));
            }
            let json = serde_json::to_string_pretty(&isa).expect("a spec always serializes");
            write(output, json + "\n")
        }
        [cmd, input, output] if cmd == "check-contract" => {
            let contract = Contract::from_json(&read(input)?).map_err(|e| vec![e])?;
            let mut errors = Vec::new();
            check_system::check_contract(&contract, &mut errors);
            if !errors.is_empty() {
                return Err(errors);
            }
            write(output, serde_json::to_string_pretty(&contract).expect("a contract always serializes") + "\n")
        }
        [cmd, input, output] if cmd == "sv-contract-package" || cmd == "sv-contract-skeleton" => {
            let contract = Contract::from_json(&read(input)?).map_err(|e| vec![e])?;
            let emit = if cmd == "sv-contract-package" { emit::sv_device::package } else { emit::sv_device::skeleton };
            write(output, emit(&contract).map_err(|e| vec![e])?)
        }
        [cmd, input, output] if cmd == "rust-contract" => {
            let contract = Contract::from_json(&read(input)?).map_err(|e| vec![e])?;
            write(output, emit::rust_contract::emit(&contract).map_err(|e| vec![e])?)
        }
        [cmd, input, output] if cmd == "rust-simple-logic" => {
            let device = Device::from_json(&read(input)?).map_err(|e| vec![e])?;
            write(output, emit::rust_simple_logic::emit(&device).map_err(|e| vec![e])?)
        }
        [cmd, input, output] if cmd == "sv-device" => {
            let device = Device::from_json(&read(input)?).map_err(|e| vec![e])?;
            write(output, emit::sv_device::emit(&device).map_err(|e| vec![e])?)
        }
        [cmd, input, output] if cmd == "check-simple-device" => {
            let device = Device::from_json(&read(input)?).map_err(|e| vec![e])?;
            check_system::check_simple_device(&device)?;
            write(output, serde_json::to_string_pretty(&device).expect("a device always serializes") + "\n")
        }
        [cmd, input, isa, devices, output] if cmd == "check-system" => {
            let mut system = System::from_json(&read(input)?).map_err(|e| vec![e])?;
            system.isa = Some(Isa::from_json(&read(isa)?).map_err(|e| vec![e])?);
            let devices: BTreeMap<String, DeviceInfo> =
                serde_json::from_str(&read(devices)?).map_err(|e| vec![format!("malformed devices: {e}")])?;
            check_system::resolve(&mut system, &devices, &|path| read(path).map_err(|e| e.join("; ")))
                .map_err(|e| vec![e])?;
            check_system::check(&system)?;
            let json = serde_json::to_string_pretty(&system).expect("a system always serializes");
            write(output, json + "\n")
        }
        [cmd, input, program, parts, output] if cmd == "sv-flashed" => {
            let system = System::from_json(&read(input)?).map_err(|e| vec![e])?;
            let program = std::fs::read(program).map_err(|e| vec![format!("{program}: {e}")])?;
            let parts: Parts =
                serde_json::from_str(&read(parts)?).map_err(|e| vec![format!("malformed parts: {e}")])?;
            let mut devices = BTreeMap::new();
            for (name, p) in parts.devices {
                let spec = match p.spec {
                    Some(path) => Some(Device::from_json(&read(&path)?).map_err(|e| vec![e])?),
                    None => None,
                };
                let rtl = p
                    .rtl
                    .into_iter()
                    .map(|path| Ok((path.clone(), read(&path)?)))
                    .collect::<Result<_, Vec<String>>>()?;
                devices.insert(name, emit::sv_system::Part { spec, rtl });
            }
            let sv = emit::sv_system::flashed_file(&system, &devices, &read(&parts.core)?, &program);
            write(output, sv.map_err(|e| vec![e])?)
        }
        [cmd, input, output]
            if cmd.starts_with("rust-system-")
                || cmd.starts_with("system-")
                || matches!(
                    cmd.as_str(),
                    "symbols" | "sv-system" | "rtl-system-testbench" | "rtl-flashed-testbench"
                ) =>
        {
            let generate = match cmd.as_str() {
                "symbols" => emit::symbols::emit,
                "system-md" => emit::system_md::emit,
                "rust-system-lib" => emit::rust_system_lib::emit,
                "rust-system-system" => emit::rust_system::emit,
                "rust-system-sim-main" => emit::rust_cli::emit_system_sim,
                "rust-system-playground" => emit::rust_playground::emit_system,
                "sv-system" => emit::sv_system::emit,
                "rtl-system-testbench" => emit::rtl_testbench::emit_system,
                "rtl-flashed-testbench" => emit::rtl_testbench::emit_flashed,
                _ => return Err(vec![format!("unknown generator {cmd:?}")]),
            };
            let system = System::from_json(&read(input)?).map_err(|e| vec![e])?;
            write(output, generate(&system).map_err(|e| vec![e])?)
        }
        [cmd, input, output] => {
            let generate = match cmd.as_str() {
                "highlight" => emit::highlight::emit,
                "md" => |isa: &Isa| Ok(emit::md::emit(isa)),
                "rust-lib" => emit::rust_lib::emit,
                "rust-insn" => emit::rust_insn::emit,
                "rust-machine" => emit::rust_machine::emit,
                "rust-execute" => emit::rust_execute::emit,
                "rust-disasm" => emit::rust_disasm::emit,
                "rust-asm" => emit::rust_asm::emit,
                "rust-sim" => emit::rust_sim::emit,
                "rust-conformance" => emit::rust_conformance::emit,
                "rust-osa" => emit::rust_osa::emit,
                "rust-osa-test" => emit::rust_osa_test::emit,
                "rust-osa-main" => emit::rust_osa_main::emit,
                "rust-playground" => emit::rust_playground::emit,
                "sv-core" => emit::sv_core::emit,
                "rtl-testbench" => emit::rtl_testbench::emit,
                "rust-corpus-main" => emit::rust_corpus::emit,
                "rust-asm-main" => emit::rust_cli::emit_asm,
                "rust-sim-main" => emit::rust_cli::emit_sim,
                _ => return Err(vec![format!("unknown generator {cmd:?}")]),
            };
            let isa = Isa::from_json(&read(input)?).map_err(|e| vec![e])?;
            write(output, generate(&isa).map_err(|e| vec![e])?)
        }
        _ => Err(vec!["usage: onespec <check|generator> <in> <out>".into()]),
    }
}

/// What `sv-flashed` builds a system from.
#[derive(serde::Deserialize)]
struct Parts {
    core: String,
    devices: BTreeMap<String, PartPaths>,
}

#[derive(serde::Deserialize)]
struct PartPaths {
    spec: Option<String>,
    rtl: Vec<String>,
}

fn read(path: &str) -> Result<String, Vec<String>> {
    std::fs::read_to_string(path).map_err(|e| vec![format!("{path}: {e}")])
}

fn write(path: &str, text: String) -> Result<(), Vec<String>> {
    std::fs::write(path, text).map_err(|e| vec![format!("{path}: {e}")])
}

fn isa_format<'a>(formats: &'a [Format], name: &str) -> &'a Format {
    formats.iter().find(|f| f.name == name).expect("formats were checked")
}
