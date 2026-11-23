//! The `disasm` module: `Display` for `Insn`, rendering each instruction
//! through its assembly template.

use super::rust::{header, ident, pascal};
use crate::spec::{Field, Isa, RegFile, placeholders};
use std::fmt::Write;

pub fn emit(isa: &Isa) -> Result<String, String> {
    super::rust::check_names(isa)?;
    let mut o = header(&isa.name, "disassembly: instructions as assembly text.");
    o += "use crate::insn::Insn;\nuse core::fmt;\n";
    for r in &isa.regfiles {
        let names: Vec<String> = register_names(r).iter().map(|n| format!("{n:?}")).collect();
        writeln!(o, "\n/// Assembly names of the `{}` registers, by index.", r.name).unwrap();
        writeln!(o, "pub const {}: [&str; {}] = [{}];", names_const(r), r.count, names.join(", ")).unwrap();
    }
    o += "\nimpl fmt::Display for Insn {\n    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {\n        match *self {\n";
    for i in &isa.insns {
        let fmt = isa.format(&i.format).unwrap();
        let template = i.asm_template(fmt);
        let mut text = template.clone();
        let mut args = Vec::new();
        for p in placeholders(&template)? {
            let x = fmt.fields.iter().find(|x| x.name == p).unwrap();
            text = text.replacen(&format!("{{{p}}}"), "{}", 1);
            args.push(arg(isa, x));
        }
        let ops: Vec<String> = fmt.operands().map(|x| ident(&x.name)).collect();
        let pat =
            if ops.is_empty() { pascal(&i.name) } else { format!("{} {{ {} }}", pascal(&i.name), ops.join(", ")) };
        let args: String = args.iter().map(|a| ", ".to_string() + a).collect();
        writeln!(o, "            Insn::{pat} => write!(f, {text:?}{args}),").unwrap();
    }
    o += "        }\n    }\n}\n\n";
    o += "/// The name of register `i`, or `?` if it does not exist.\n";
    o += "fn reg(names: &[&'static str], i: usize) -> &'static str {\n    names.get(i).copied().unwrap_or(\"?\")\n}\n";
    if isa.formats.iter().flat_map(|f| &f.fields).any(|x| x.signed) {
        o += "\n/// The low `bits` bits of `v` as a signed number.\n";
        o += "fn signed(v: u64, bits: u32) -> i64 {\n    ((v << (64 - bits)) as i64) >> (64 - bits)\n}\n";
    }
    Ok(o)
}

/// Each register's alias, or `<file><index>` without one.
pub fn register_names(r: &RegFile) -> Vec<String> {
    (0..r.count as usize).map(|i| r.aliases.get(i).cloned().unwrap_or(format!("{}{i}", r.name))).collect()
}

/// `x` -> `X_NAMES`.
pub fn names_const(r: &RegFile) -> String {
    format!("{}_NAMES", r.name.to_uppercase())
}

/// The expression printing operand `x`.
fn arg(isa: &Isa, x: &Field) -> String {
    let v = ident(&x.name);
    match &x.regfile {
        Some(file) => {
            let r = isa.regfiles.iter().find(|r| &r.name == file).unwrap();
            format!("reg(&{}, {v} as usize)", names_const(r))
        }
        None if x.signed => format!("signed({v} as u64, {})", x.width),
        None => v,
    }
}
