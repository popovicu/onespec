//! The `osa` module of an ISA crate whose spec has an `osa` section: what
//! the OSA compiler needs, as constants, and access to the registers it
//! uses by their roles.

use super::rust::{exact_uint, header, ident};
use crate::spec::Isa;
use std::fmt::Write;

pub fn emit(isa: &Isa) -> Result<String, String> {
    let osa = isa.osa.as_ref().ok_or("the spec has no osa section")?;
    let w = exact_uint(isa.word_bits, "words")?;
    let mut o = header(&isa.name, "for OSA: how its compiler targets this ISA.");
    o += "use crate::Machine;\n\n";
    writeln!(o, "pub const WORD_BITS: u32 = {};", isa.word_bits).unwrap();
    writeln!(o, "pub const BIG_ENDIAN: bool = {};\n", isa.endian == crate::spec::Endian::Big).unwrap();
    o += "/// Each role (sp, link, a, b, t, u) and the register that plays it.\n";
    o += "pub const REGISTERS: [(&str, &str); 6] = [\n";
    for (role, name) in osa.roles() {
        writeln!(o, "    ({role:?}, {name:?}),").unwrap();
    }
    o += "];\n\n/// Each operation and its recipe.\npub const RECIPES: &[(&str, &str)] = &[\n";
    for (name, text) in &osa.recipes {
        writeln!(o, "    ({name:?}, {text:?}),").unwrap();
    }
    o += "];\n\n";
    // Register access by role, for running recipes on a `Machine`.
    let mut get = String::new();
    let mut set = String::new();
    for (role, name) in osa.roles() {
        let (file, i) = isa.register(name).expect("osa registers were checked");
        writeln!(get, "        {role:?} => m.{}[{i}] as u64,", ident(&file.name)).unwrap();
        writeln!(set, "        {role:?} => m.set_{}({i}, value as {w}),", file.name).unwrap();
    }
    write!(
        o,
        "/// The register playing `role`.\npub fn register(m: &Machine, role: &str) -> u64 {{\n    match role {{\n{get}        _ => panic!(\"no role {{role}}\"),\n    }}\n}}\n\n"
    )
    .unwrap();
    write!(
        o,
        "/// Sets the register playing `role`.\npub fn set_register(m: &mut Machine, role: &str, value: u64) {{\n    match role {{\n{set}        _ => panic!(\"no role {{role}}\"),\n    }}\n}}\n"
    )
    .unwrap();
    Ok(o)
}
