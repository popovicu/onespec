//! The `machine` module: architectural state, the memory bus, and (in
//! `rust_execute`) what each instruction does to them.

use super::rust::{doc, exact_uint, header, ident};
use super::rust_disasm::names_const;
use crate::spec::{Endian, Isa};
use std::fmt::Write;

pub fn emit(isa: &Isa) -> Result<String, String> {
    super::rust::check_names(isa)?;
    let w = exact_uint(isa.word_bits, "words")?;
    let a = exact_uint(isa.address_bits, "addresses")?;
    let t = exact_uint(isa.insn_bits, "instructions")?;
    let mut o = header(&isa.name, "machine: registers, pc, and the memory bus.");
    let names: Vec<String> = isa.regfiles.iter().map(names_const).collect();
    writeln!(o, "use crate::disasm::{{{}}};\nuse alloc::{{format, string::String, vec::Vec}};\n", names.join(", "))
        .unwrap();
    o += "/// Memory and devices, one byte at a time.\n///\n/// The access functions below take the bus last, so that an address or\n/// value argument may itself read memory.\npub trait Bus {\n";
    writeln!(o, "    fn read(&mut self, addr: {a}) -> u8;\n    fn write(&mut self, addr: {a}, value: u8);\n}}\n")
        .unwrap();

    o += "/// The architectural state.\n#[derive(Debug, Clone, PartialEq, Eq)]\npub struct Machine {\n";
    writeln!(o, "    pub pc: {a},").unwrap();
    for r in &isa.regfiles {
        o += &doc("    ", "///", &r.doc);
        writeln!(o, "    pub {}: [{}; {}],", ident(&r.name), exact_uint(r.width, "registers")?, r.count).unwrap();
    }
    for r in &isa.state {
        writeln!(o, "    /// A state register.\n    pub {}: {w},", ident(&r.name)).unwrap();
    }
    o += "}\n\nimpl Default for Machine {\n    fn default() -> Self {\n        Self::new()\n    }\n}\n\nimpl Machine {\n";
    o += "    /// Everything zero, except constant registers, which hold their value,\n";
    o += "    /// and state registers, which hold their reset value.\n";
    o += "    pub fn new() -> Machine {\n";
    let mut files: Vec<String> = isa.regfiles.iter().map(|r| format!("{}: [0; {}]", ident(&r.name), r.count)).collect();
    files.extend(isa.state.iter().map(|r| format!("{}: {:#x}", ident(&r.name), r.reset)));
    let constants: Vec<String> = isa
        .regfiles
        .iter()
        .flat_map(|r| {
            r.constants.iter().map(move |c| format!("        m.{}[{}] = {:#x};\n", ident(&r.name), c.index, c.value))
        })
        .collect();
    if constants.is_empty() {
        writeln!(o, "        Machine {{ pc: 0, {} }}\n    }}", files.join(", ")).unwrap();
    } else {
        writeln!(o, "        let mut m = Machine {{ pc: 0, {} }};", files.join(", ")).unwrap();
        o += &(constants.concat() + "        m\n    }\n");
    }
    for r in &isa.regfiles {
        let rt = exact_uint(r.width, "registers")?;
        writeln!(o, "\n    /// Writes register `i` of `{}`. Writes to constant registers are ignored.", r.name)
            .unwrap();
        writeln!(o, "    pub fn set_{}(&mut self, i: usize, value: {rt}) {{", r.name).unwrap();
        if !r.constants.is_empty() {
            let idx: Vec<String> = r.constants.iter().map(|c| c.index.to_string()).collect();
            writeln!(o, "        if matches!(i, {}) {{\n            return;\n        }}", idx.join(" | ")).unwrap();
        }
        writeln!(o, "        self.{}[i] = value;\n    }}", ident(&r.name)).unwrap();
    }
    let hex = |bits: u32| bits.div_ceil(4) as usize + 2;
    o += "\n    /// What differs from `other`: one `name: ours vs theirs` line per register.\n";
    o += "    pub fn diff(&self, other: &Machine) -> Vec<String> {\n        let mut out = Vec::new();\n";
    writeln!(o, "        if self.pc != other.pc {{").unwrap();
    let d = hex(isa.address_bits);
    writeln!(o, "            out.push(format!(\"pc: {{:#0{d}x}} vs {{:#0{d}x}}\", self.pc, other.pc));\n        }}")
        .unwrap();
    for r in &isa.regfiles {
        let (f, d) = (ident(&r.name), hex(r.width));
        writeln!(o, "        for (i, name) in {}.iter().enumerate() {{", names_const(r)).unwrap();
        writeln!(o, "            if self.{f}[i] != other.{f}[i] {{").unwrap();
        writeln!(
            o,
            "                out.push(format!(\"{{name}}: {{:#0{d}x}} vs {{:#0{d}x}}\", self.{f}[i], other.{f}[i]));"
        )
        .unwrap();
        o += "            }\n        }\n";
    }
    for r in &isa.state {
        let (f, d) = (ident(&r.name), hex(isa.word_bits));
        writeln!(o, "        if self.{f} != other.{f} {{").unwrap();
        writeln!(o, "            out.push(format!(\"{}: {{:#0{d}x}} vs {{:#0{d}x}}\", self.{f}, other.{f}));", r.name)
            .unwrap();
        o += "        }\n";
    }
    o += "        out\n    }\n}\n";

    let (order, what) = match isa.endian {
        Endian::Little => ("i", "little-endian"),
        Endian::Big => ("(n - 1 - i)", "big-endian"),
    };
    let mut access = |bits: u32, ty: &str, name: &str| {
        let n = bits / 8;
        writeln!(o, "\n/// Reads {bits} bits at `addr`, {what}.").unwrap();
        writeln!(o, "pub fn {name}(addr: {a}, bus: &mut impl Bus) -> {ty} {{").unwrap();
        if n == 1 {
            let cast = if ty == "u8" { String::new() } else { format!(" as {ty}") };
            writeln!(o, "    bus.read(addr){cast}\n}}").unwrap();
            return;
        }
        writeln!(o, "    let n = {n};\n    let mut value: {ty} = 0;\n    for i in 0..n {{").unwrap();
        writeln!(
            o,
            "        value |= (bus.read(addr.wrapping_add(i as {a})) as {ty}) << (8 * {order});\n    }}\n    value\n}}"
        )
        .unwrap();
    };
    access(isa.insn_bits, t, "fetch");
    for bits in (8..=isa.word_bits).step_by(8) {
        access(bits, w, &format!("load{bits}"));
    }
    for bits in (8..=isa.word_bits).step_by(8) {
        let n = bits / 8;
        writeln!(o, "\n/// Writes the low {bits} bits of `value` at `addr`, {what}.").unwrap();
        writeln!(o, "pub fn store{bits}(addr: {a}, value: {w}, bus: &mut impl Bus) {{").unwrap();
        if n == 1 {
            let cast = if w == "u8" { "" } else { " as u8" };
            writeln!(o, "    bus.write(addr, value{cast});\n}}").unwrap();
            continue;
        }
        writeln!(o, "    let n = {n};\n    for i in 0..n {{").unwrap();
        writeln!(o, "        bus.write(addr.wrapping_add(i as {a}), (value >> (8 * {order})) as u8);\n    }}\n}}")
            .unwrap();
    }
    Ok(o)
}
