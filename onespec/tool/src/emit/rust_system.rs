//! The `system` module of a system's crate: `Devices`, every device on the
//! ISA's bus at its address, and `System`, the ISA's machine on that bus,
//! which implements the ISA's `Sim`.

use super::rust::{exact_uint, header, ident, snake};
use crate::system::System;
use std::fmt::Write;

pub fn emit(system: &System) -> Result<String, String> {
    let isa = system.isa.as_ref().expect("checked systems carry their ISA");
    snake("system", &system.name)?;
    for p in &system.devices {
        snake("device instance", &p.name)?;
    }
    let a = exact_uint(isa.address_bits, "addresses")?;
    let mut o = header(&system.name, "system: the devices on the bus, and a simulator of it all.");
    let paths: Vec<(String, String)> = system.devices.iter().map(|p| p.rust_paths()).collect();
    // The traits, so that their methods can be called.
    let mut traits: Vec<&String> = paths.iter().map(|(_, t)| t).collect();
    traits.sort();
    traits.dedup();
    for t in traits {
        writeln!(o, "use {t} as _;").unwrap();
    }
    writeln!(o, "use alloc::vec::Vec;\nuse {}::{{Bus, Fault, Machine, Sim, sim::Recording}};\n", isa.name).unwrap();
    o += "/// Every device of the system, at its address. Addresses no device\n";
    o += "/// answers read as 0 and ignore writes.\n";
    o += "#[derive(Default)]\npub struct Devices {\n";
    for (p, (t, _)) in system.devices.iter().zip(&paths) {
        writeln!(o, "    /// At {:#x}.\n    pub {}: {t},", p.base, ident(&p.name)).unwrap();
    }
    // One match arm per device, even when there is only one.
    o += "}\n\n#[allow(clippy::single_match)]\nimpl Bus for Devices {\n";
    for (signature, call, otherwise) in [
        (format!("fn read(&mut self, addr: {a}) -> u8"), "read(OFFSET)", "0"),
        (format!("fn write(&mut self, addr: {a}, value: u8)"), "write(OFFSET, value)", "{}"),
    ] {
        writeln!(o, "    {signature} {{\n        match addr {{").unwrap();
        for p in &system.devices {
            let c = p.contract();
            let w = exact_uint(c.word_bits, "device words")?;
            let offset = match (p.base, w == a) {
                (0, true) => "addr".to_string(),
                (0, false) => format!("addr as {w}"),
                (base, true) => format!("addr - {base:#x}"),
                (base, false) => format!("(addr - {base:#x}) as {w}"),
            };
            let (lo, hi) = (p.base, p.base + (c.size - 1));
            writeln!(
                o,
                "            {lo:#x}..={hi:#x} => self.{}.{},",
                ident(&p.name),
                call.replace("OFFSET", &offset)
            )
            .unwrap();
        }
        writeln!(o, "            _ => {otherwise},\n        }}\n    }}").unwrap();
    }
    o += "}\n\nimpl Devices {\n    /// One instruction's time passing, for every device in turn.\n    pub fn tick(&mut self) {\n";
    for p in &system.devices {
        writeln!(o, "        self.{}.tick();", ident(&p.name)).unwrap();
    }
    o += "    }\n\n    /// Whether any device's interrupt line is high.\n    pub fn irq(&self) -> bool {\n";
    let lines: Vec<String> =
        system.devices.iter().filter(|p| p.contract().irq).map(|p| format!("self.{}.irq()", ident(&p.name))).collect();
    writeln!(o, "        {}", if lines.is_empty() { "false".into() } else { lines.join(" || ") }).unwrap();
    o += "    }\n}\n";
    o += &SYSTEM.replace("ADDR", a);
    Ok(o)
}

/// ADDR is filled in.
const SYSTEM: &str = r#"
/// The ISA's machine on this system's bus. A `Sim`, so it can be run and
/// tested like any simulator of the ISA.
#[derive(Default)]
pub struct System {
    pub machine: Machine,
    pub devices: Devices,
    writes: Vec<(ADDR, u8)>,
}

impl Sim for System {
    /// Resets everything, then writes `program` over the bus from address 0:
    /// whatever device answers there keeps it.
    fn load(&mut self, program: &[u8]) {
        *self = System::default();
        for (i, &byte) in program.iter().enumerate() {
            self.devices.write(i as ADDR, byte);
        }
    }
    fn set_state(&mut self, state: &Machine) {
        self.machine = state.clone();
    }
    /// Takes an interrupt, if a device asks for one and the machine takes
    /// it now; otherwise runs one instruction, then ticks every device.
    fn step(&mut self) -> Result<(), Fault> {
        if self.devices.irq() && self.machine.interrupt() {
            self.writes.clear();
            return Ok(());
        }
        let mut bus = Recording::new(&mut self.devices);
        let result = self.machine.step(&mut bus);
        self.writes = bus.writes;
        result?;
        self.devices.tick();
        Ok(())
    }
    fn state(&self) -> Machine {
        self.machine.clone()
    }
    fn read(&mut self, addr: ADDR) -> u8 {
        self.devices.read(addr)
    }
    fn writes(&self) -> Vec<(ADDR, u8)> {
        self.writes.clone()
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::wide_system;

    #[test]
    fn devices_with_a_line_ask_for_interrupts() {
        let none = emit(&wide_system()).unwrap();
        assert!(none.contains("    pub fn irq(&self) -> bool {\n        false\n    }\n"), "{none}");
        let mut s = wide_system();
        for i in [2, 5] {
            s.devices[i].contract.as_mut().unwrap().irq = true;
        }
        let two = emit(&s).unwrap();
        assert!(two.contains("        self.pins.irq() || self.timer.irq()\n"), "{two}");
        assert!(two.contains("if self.devices.irq() && self.machine.interrupt() {"), "{two}");
    }

    #[test]
    fn names_become_rust_fields_and_crates() {
        assert!(emit(&wide_system()).is_ok());
        let mut s = wide_system();
        s.devices[1].name = "crate".into();
        let want = "device instance name crate must be lower snake case, and not self, super, or crate";
        assert_eq!(emit(&s), Err(want.into()));
        let mut s = wide_system();
        s.name = "Board".into();
        assert_eq!(emit(&s), Err("system name Board must be lower snake case, and not self, super, or crate".into()));
    }
}
