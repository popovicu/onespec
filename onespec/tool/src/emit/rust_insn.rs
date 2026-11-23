//! The `insn` module: the `Insn` enum with `encode`, `decode`, and `name`.

use super::rust::{doc, exact_uint, header, ident, pascal, uint};
use crate::spec::{Insn, Isa, mask};
use std::fmt::Write;

pub fn emit(isa: &Isa) -> Result<String, String> {
    super::rust::check_names(isa)?;
    let t = exact_uint(isa.insn_bits, "instructions")?;
    let mut o = header(&isa.name, "instructions: the `Insn` type, encoding, and decoding.");
    writeln!(o, "/// One `{}` instruction. Operands hold the raw bits of their fields.", isa.name).unwrap();
    o += "#[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub enum Insn {\n";
    for i in &isa.insns {
        o += &doc("    ", "///", &i.doc);
        writeln!(o, "    {},", pattern(isa, i, true)).unwrap();
    }
    o += "}\n\nimpl Insn {\n";
    o += "    /// The instruction's bits. Operand bits beyond their field's width are dropped.\n";
    writeln!(o, "    pub fn encode(self) -> {t} {{\n        match self {{").unwrap();
    for i in &isa.insns {
        let f = isa.format(&i.format).unwrap();
        let (_, value) = i.match_bits(f);
        let mut terms = vec![format!("{value:#x}")];
        for (x, lsb) in f.layout().into_iter().filter(|(x, _)| !x.fixed) {
            let v = if uint(x.width) == t { ident(&x.name) } else { format!("({} as {t})", ident(&x.name)) };
            let v = format!("({v} & {:#x})", mask(x.width));
            terms.push(if lsb == 0 { v } else { format!("({v} << {lsb})") });
        }
        if value == 0 && terms.len() > 1 {
            terms.remove(0);
        }
        writeln!(o, "            {} => {},", pattern(isa, i, false), terms.join(" | ")).unwrap();
    }
    o += "        }\n    }\n\n";
    o += "    /// The instruction `bits` encode, if any. Bits naming a register that\n";
    o += "    /// does not exist are not an instruction.\n";
    writeln!(o, "    pub fn decode(bits: {t}) -> Option<Insn> {{").unwrap();
    for i in &isa.insns {
        let f = isa.format(&i.format).unwrap();
        let (m, v) = i.match_bits(f);
        let fields: Vec<String> = f
            .layout()
            .into_iter()
            .filter(|(x, _)| !x.fixed)
            .map(|(x, lsb)| {
                let shifted = if lsb == 0 { "bits".to_string() } else { format!("(bits >> {lsb})") };
                let cast = if uint(x.width) == t { String::new() } else { format!(" as {}", uint(x.width)) };
                format!("{}: ({shifted} & {:#x}){cast}", ident(&x.name), mask(x.width))
            })
            .collect();
        let build = if fields.is_empty() {
            pascal(&i.name)
        } else {
            format!("{} {{ {} }}", pascal(&i.name), fields.join(", "))
        };
        let mut test =
            if m == mask(isa.insn_bits) { format!("bits == {v:#x}") } else { format!("bits & {m:#x} == {v:#x}") };
        // A register field that can name more registers than its file has.
        for (x, lsb) in f.layout() {
            let Some(file) = &x.regfile else { continue };
            let count = isa.regfiles.iter().find(|r| &r.name == file).unwrap().count as u64;
            if count < 1 << x.width {
                write!(test, " && (bits >> {lsb}) & {:#x} < {count}", mask(x.width)).unwrap();
            }
        }
        writeln!(o, "        if {test} {{\n            return Some(Insn::{build});\n        }}").unwrap();
    }
    o += "        None\n    }\n\n";
    o += "    /// The mnemonic.\n    pub fn name(self) -> &'static str {\n        match self {\n";
    for i in &isa.insns {
        let any = if isa.format(&i.format).unwrap().operands().next().is_some() { " { .. }" } else { "" };
        writeln!(o, "            Insn::{}{any} => {:?},", pascal(&i.name), i.name).unwrap();
    }
    o += "        }\n    }\n}\n";
    Ok(o)
}

/// `Add { rd: u8, rs1: u8 }` (a declaration) or `Insn::Add { rd, rs1 }` (a
/// pattern binding every operand).
fn pattern(isa: &Isa, i: &Insn, declare: bool) -> String {
    let f = isa.format(&i.format).unwrap();
    let ops: Vec<String> = f
        .operands()
        .map(|x| if declare { format!("{}: {}", ident(&x.name), uint(x.width)) } else { ident(&x.name) })
        .collect();
    let name = if declare { pascal(&i.name) } else { format!("Insn::{}", pascal(&i.name)) };
    if ops.is_empty() { name } else { format!("{name} {{ {} }}", ops.join(", ")) }
}
