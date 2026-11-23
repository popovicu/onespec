//! A test, for an ISA with an `osa` section, that runs every recipe on the
//! ISA's reference simulator and checks it with `onespec_osa::verify`.

use super::rust::{exact_uint, header};
use crate::spec::Isa;

pub fn emit(isa: &Isa) -> Result<String, String> {
    isa.osa.as_ref().ok_or("the spec has no osa section")?;
    let a = exact_uint(isa.address_bits, "addresses")?;
    let mut o = header(&isa.name, "OSA recipes, checked on the reference simulator.");
    o += &TEST.replace("ISA", &isa.name).replace("ADDR", a);
    Ok(o)
}

/// ISA and ADDR are filled in.
const TEST: &str = r#"use ISA::osa;
use ISA::sim::Recording;
use ISA::{Reference, Sim};
use onespec_osa::verify::{Outcome, Runner, Target, verify};

/// Runs programs on the reference simulator.
struct Isa;

impl Runner for Isa {
    fn run(&mut self, program: &str, registers: &[(&str, u64)], memory: &[(u64, u8)]) -> Result<Outcome, String> {
        let bytes = ISA::asm::assemble(program).map_err(|(line, e)| format!("{e:?} at line {line} of\n{program}"))?;
        let mut sim = Reference::new();
        sim.load(&bytes);
        for &(addr, value) in memory {
            sim.memory.0.insert(addr as ADDR, value);
        }
        let mut state = sim.state();
        for &(role, value) in registers {
            osa::set_register(&mut state, role, value);
        }
        sim.set_state(&state);
        let (mut reads, mut writes) = (Vec::new(), Vec::new());
        for _ in 0..10_000 {
            let pc = sim.state().pc;
            let at_end = pc as usize == bytes.len();
            if !at_end {
                let mut bus = Recording::new(&mut sim.memory);
                let result = sim.machine.step(&mut bus);
                // Reads within the program are instruction fetches.
                reads.extend(bus.reads.iter().map(|&addr| addr as u64).filter(|&addr| addr >= bytes.len() as u64));
                writes.extend(bus.writes.iter().map(|&(addr, value)| (addr as u64, value)));
                result.map_err(|fault| format!("{fault:?} in\n{program}"))?;
            }
            let halted = !at_end && sim.state().pc == pc;
            if at_end || halted {
                let state = sim.state();
                let registers = osa::REGISTERS.iter().map(|(r, _)| (r.to_string(), osa::register(&state, r)));
                let memory = sim.memory.0.iter().map(|(&addr, &value)| (addr as u64, value));
                return Ok(Outcome { registers: registers.collect(), memory: memory.collect(), reads, writes, halted });
            }
        }
        Err(format!("never reached the end of\n{program}"))
    }
}

fn target<'a>(recipes: &'a [(&'a str, &'a str)]) -> Target<'a> {
    Target { word_bits: osa::WORD_BITS, big_endian: osa::BIG_ENDIAN, registers: &osa::REGISTERS, recipes }
}

#[test]
fn recipes_do_what_they_say() {
    assert_eq!(verify(&target(osa::RECIPES), &mut Isa), Vec::<String>::new());
}

fn recipe(name: &str) -> &'static str {
    osa::RECIPES.iter().find(|(n, _)| *n == name).unwrap().1
}

/// The errors of the ISA's recipes with `add` replaced by `text`.
fn add_replaced(text: &str) -> Vec<String> {
    let recipes: Vec<(&str, &str)> =
        osa::RECIPES.iter().map(|&(name, t)| if name == "add" { (name, text) } else { (name, t) }).collect();
    verify(&target(&recipes), &mut Isa)
}

#[test]
fn a_wrong_recipe_is_caught() {
    let errors = add_replaced(recipe("sub"));
    assert!(errors.len() == 1 && errors[0].starts_with("recipe add: "), "{errors:?}");
}

/// An add that also pushes `a`, then moves `sp` back, gives the right sum,
/// but writes to memory, which a device there would see.
#[test]
fn a_stray_write_is_caught() {
    let word = (osa::WORD_BITS / 8).to_string();
    let errors = add_replaced(&[recipe("add"), recipe("push"), &recipe("adjust_sp").replace("{k}", &word)].join("\n"));
    assert!(errors.len() == 1 && errors[0].starts_with("recipe add: wrote the bytes at "), "{errors:?}");
}

/// An add that also loads the word at `sp` into `t` gives the right sum,
/// but reads memory, which a device there would see.
#[test]
fn a_stray_read_is_caught() {
    let load = recipe(&format!("load{}", osa::WORD_BITS));
    let into_t = |text: &str| text.replace("{a}", "{t}").replace("{k}", "0");
    let errors = add_replaced(&[recipe("add"), &into_t(recipe("frame")), &into_t(load)].join("\n"));
    assert!(errors.len() == 1 && errors[0].starts_with("recipe add: read the bytes at "), "{errors:?}");
}
"#;
