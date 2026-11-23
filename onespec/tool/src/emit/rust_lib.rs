//! The crate root of a generated ISA crate.

use super::rust::{doc, header};
use crate::spec::Isa;

pub fn emit(isa: &Isa) -> Result<String, String> {
    super::rust::check_names(isa)?;
    let mut o = header(&isa.name, "instruction set.");
    if !isa.doc.is_empty() {
        o = o.replacen("\n//!\n", &format!("\n//!\n{}//!\n", doc("", "//!", &isa.doc)), 1);
    }
    o += "#![no_std]\n\nextern crate alloc;\n\npub mod asm;\npub mod conformance;\npub mod disasm;\npub mod execute;\npub mod insn;\npub mod machine;\n";
    if isa.osa.is_some() {
        o += "pub mod osa;\n";
    }
    o += "pub mod sim;\n\npub use execute::Fault;\npub use insn::Insn;\npub use machine::{Bus, Machine};\npub use sim::{Reference, Sim};\n";
    Ok(o)
}
