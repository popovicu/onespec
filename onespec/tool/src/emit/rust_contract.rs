//! An MMIO contract's crate: the device's word, size, and named offsets,
//! and the trait its logic implements.

use super::rust::{doc, exact_uint, header, ident, pascal, snake};
use crate::system::Contract;
use std::fmt::Write;

pub fn emit(c: &Contract) -> Result<String, String> {
    snake("device", &c.name)?;
    if matches!(pascal(&c.name).as_str(), "Word" | "Default" | "Vec") {
        return Err(format!("device {}: its type, {}, clashes with generated Rust", c.name, pascal(&c.name)));
    }
    if let Some(n) =
        c.consts.keys().find(|n| matches!(n.as_str(), "Word" | "SIZE" | "self" | "Self" | "crate" | "super"))
    {
        return Err(format!("device {}: constant name {n} clashes with generated Rust", c.name));
    }
    let methods: Vec<String> =
        c.ports.iter().map(|p| if p.input { format!("set_{}", p.name) } else { p.name.clone() }).collect();
    if let Some(m) = methods.iter().find(|m| {
        matches!(m.as_str(), "read" | "write" | "default")
            || (c.irq && m.as_str() == "irq")
            || methods.iter().filter(|o| o == m).count() > 1
    }) {
        return Err(format!("device {}: port method {m} clashes with generated Rust", c.name));
    }
    let w = exact_uint(c.word_bits, "device words")?;
    let mut o = header(&c.name, "contract: what the bus and programs see of the device.");
    o += "#![no_std]\n\n";
    writeln!(o, "/// The device's word.\npub type Word = {w};\n").unwrap();
    writeln!(o, "/// Bytes of address space the device answers.\npub const SIZE: u64 = {:#x};", c.size).unwrap();
    if !c.consts.is_empty() {
        o += "\n// Named offsets within the device.\n";
    }
    for (n, v) in &c.consts {
        if *n != n.to_uppercase() {
            o += "#[allow(non_upper_case_globals)]\n";
        }
        writeln!(o, "pub const {}: Word = {v:#x};", ident(n)).unwrap();
    }
    o += "\n";
    o += &doc("", "///", &c.doc);
    writeln!(o, "/// What a `{}` does: the bus reads and writes single bytes at offsets\n/// within it, and its ports connect it to the outside.", c.name).unwrap();
    writeln!(o, "pub trait {}: Default {{", pascal(&c.name)).unwrap();
    o += "    /// The byte at `offset`.\n    fn read(&mut self, offset: Word) -> u8;\n";
    o += "    /// Writes the byte `value` at `offset`.\n    fn write(&mut self, offset: Word, value: u8);\n";
    o += "    /// Called once per instruction, after it; does nothing unless overridden.\n    fn tick(&mut self) {}\n";
    if c.irq {
        o += "    /// Whether the device's interrupt line is high: it asks for an interrupt.\n    fn irq(&self) -> bool;\n";
    }
    for (p, m) in c.ports.iter().zip(&methods) {
        let t = exact_uint(p.bits, "ports")?;
        if p.input {
            writeln!(o, "    /// Sets the `{}` input.\n    fn {m}(&mut self, value: {t});", p.name)
        } else {
            writeln!(o, "    /// The level of the `{}` output.\n    fn {}(&self) -> {t};", p.name, ident(m))
        }
        .unwrap();
    }
    o += "}\n";
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::pins;

    #[test]
    fn names_that_clash_with_generated_rust() {
        let pins = pins().contract();
        assert!(emit(&pins).is_ok());
        let mut c = pins.clone();
        c.consts.insert("Word".into(), 0);
        assert_eq!(emit(&c), Err("device pins: constant name Word clashes with generated Rust".into()));
        let mut c = pins.clone();
        c.ports[0].name = "read".into();
        assert_eq!(emit(&c), Err("device pins: port method read clashes with generated Rust".into()));
        let mut c = pins.clone();
        c.ports[0].name = "set_buttons".into();
        assert_eq!(emit(&c), Err("device pins: port method set_buttons clashes with generated Rust".into()));
        // A port may be called irq, unless the device has an interrupt line.
        let mut c = pins.clone();
        c.ports[0].name = "irq".into();
        assert!(emit(&c).is_ok());
        c.irq = true;
        assert_eq!(emit(&c), Err("device pins: port method irq clashes with generated Rust".into()));
        for (name, error) in [
            ("word", "device word: its type, Word, clashes with generated Rust"),
            ("default", "device default: its type, Default, clashes with generated Rust"),
            ("Pins", "device name Pins must be lower snake case, and not self, super, or crate"),
            ("self", "device name self must be lower snake case, and not self, super, or crate"),
            ("_", "device name _ must be lower snake case, and not self, super, or crate"),
        ] {
            let c = Contract { name: name.into(), ..pins.clone() };
            assert_eq!(emit(&c), Err(error.into()));
        }
    }
}
