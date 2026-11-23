//! A simple MMIO device's logic crate: a type implementing its contract's
//! trait, with `read`, `write`, `tick`, and `irq` translated from its
//! semantics.
//!
//! Device semantics never read anything after assigning it (the checker
//! makes sure), so assignments write the device's state immediately.
//! Array elements out of range read as 0 and ignore writes.

use super::rust::{doc, exact_uint, header, ident, pascal};
use super::rust_expr::{Code, Cx, Types, cast, helpers, signed};
use crate::sem::ast::Place;
use crate::sem::parse::parse;
use crate::system::{Device, StateKind};
use std::fmt::Write;

pub fn emit(d: &Device) -> Result<String, String> {
    let (w, ty, contract) = (exact_uint(d.word_bits, "device words")?, pascal(&d.name), format!("{}_contract", d.name));
    let types = Types { w, s: signed(d.word_bits), a: w };
    let mut o = header(&d.name, "logic, from its spec.");
    o += "#![no_std]\n\nextern crate alloc;\n\n";
    if d.state.iter().any(|s| s.kind == StateKind::Array) {
        o += "use alloc::vec;\nuse alloc::vec::Vec;\n";
    }
    writeln!(o, "use {contract}::Word;\n").unwrap();
    o += &doc("", "///", &d.doc);
    writeln!(o, "#[derive(Debug, Clone, PartialEq, Eq)]\npub struct {ty} {{").unwrap();
    let mut init = Vec::new();
    for s in &d.state {
        let (field, value) = match s.kind {
            StateKind::Reg => ("Word".to_string(), format!("{:#x}", s.reset)),
            StateKind::Array => {
                let t = exact_uint(s.bits.unwrap(), "elements")?;
                (format!("Vec<{t}>"), format!("vec![0; {}]", s.count.unwrap()))
            }
        };
        writeln!(o, "    pub {}: {field},", ident(&s.name)).unwrap();
        init.push(format!("{}: {value}", ident(&s.name)));
    }
    let mut accessors = String::new();
    for p in &d.ports {
        let (t, n) = (exact_uint(p.bits, "ports")?, ident(&p.name));
        writeln!(o, "    pub {n}: {t},").unwrap();
        init.push(format!("{n}: 0"));
        if p.input {
            writeln!(accessors, "\n    fn set_{}(&mut self, value: {t}) {{\n        self.{n} = value;\n    }}", p.name)
        } else {
            writeln!(accessors, "\n    fn {n}(&self) -> {t} {{\n        self.{n}\n    }}")
        }
        .unwrap();
    }
    writeln!(o, "}}\n\n/// Registers at their reset values; everything else zero.").unwrap();
    writeln!(
        o,
        "impl Default for {ty} {{\n    fn default() -> Self {{\n        {ty} {{ {} }}\n    }}\n}}\n",
        init.join(", ")
    )
    .unwrap();
    let name = |n: &str| name(d, w, &contract, n);
    let element = |n: &str, i: Code| {
        let t = exact_uint(d.state.iter().find(|s| s.name == n).unwrap().bits.unwrap(), "").unwrap();
        let get = format!("self.{}.get({} as usize)", ident(n), i.atom());
        Code(
            if t == w { format!("{get}.copied().unwrap_or(0)") } else { format!("{get}.map_or(0, |&e| e as {w})") },
            true,
        )
    };
    let cx = Cx { ty: &types, name: &name, element: &element };
    let assign = |cx: &Cx, place: &Place, value: Code| assign(d, cx, place, value);
    writeln!(o, "impl {contract}::{ty} for {ty} {{").unwrap();
    o += "    #[allow(clippy::needless_late_init, unused_variables)]\n";
    o += "    fn read(&mut self, offset: Word) -> u8 {\n        let value: Word;\n";
    cx.block(&mut o, &parse(&d.read).map_err(|e| e.msg)?, 2, &assign);
    writeln!(o, "        {}\n    }}\n", cast(Code("value".into(), true), w, "u8")).unwrap();
    o += "    #[allow(unused_variables)]\n    fn write(&mut self, offset: Word, value: u8) {\n";
    if w != "u8" {
        o += "        let value = value as Word;\n";
    }
    cx.block(&mut o, &parse(&d.write).map_err(|e| e.msg)?, 2, &assign);
    o += "    }\n";
    if !d.tick.trim().is_empty() {
        o += "\n    fn tick(&mut self) {\n";
        cx.block(&mut o, &parse(&d.tick).map_err(|e| e.msg)?, 2, &assign);
        o += "    }\n";
    }
    if !d.irq.trim().is_empty() {
        let line = cx.expr(&crate::sem::parse::parse_expr(&d.irq).map_err(|e| e.msg)?);
        writeln!(o, "\n    fn irq(&self) -> bool {{\n        {} != 0\n    }}", line.atom()).unwrap();
    }
    o += &accessors;
    o += "}\n";
    o += &helpers(w, types.s, d.word_bits);
    Ok(o)
}

/// How device semantics read a name: constants from the contract, the rest
/// from the device.
fn name(d: &Device, w: &str, contract: &str, n: &str) -> Option<Code> {
    if matches!(n, "offset" | "value") {
        return Some(Code(n.into(), true));
    }
    if d.consts.contains_key(n) {
        return Some(Code(format!("{contract}::{}", ident(n)), true));
    }
    if d.state.iter().any(|s| s.name == n) {
        return Some(Code(format!("self.{}", ident(n)), true));
    }
    let p = d.ports.iter().find(|p| p.name == n)?;
    let t = exact_uint(p.bits, "").unwrap();
    Some(Code(cast(Code(format!("self.{}", ident(n)), true), t, w), t == w))
}

/// How device semantics assign: everything immediately.
fn assign(d: &Device, cx: &Cx, place: &Place, value: Code) -> String {
    let w = cx.ty.w;
    match place {
        Place::Name(n, _) if n == "value" => format!("value = {};", value.0),
        Place::Name(n, _) => match d.ports.iter().find(|p| &p.name == n) {
            Some(p) => format!("self.{} = {};", ident(n), cast(value, w, exact_uint(p.bits, "").unwrap())),
            None => format!("self.{} = {};", ident(n), value.0),
        },
        Place::Index { name, index, .. } => {
            let t = exact_uint(d.state.iter().find(|s| &s.name == name).unwrap().bits.unwrap(), "").unwrap();
            let at = cx.expr(index).atom();
            // The value may read the same array, so it is computed before the element is borrowed.
            let v = cast(value, w, t);
            format!("{{ let v = {v}; if let Some(e) = self.{}.get_mut({at} as usize) {{ *e = v; }} }}", ident(name))
        }
        Place::Mem { .. } => unreachable!("device semantics have no memory"),
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::pins;

    #[test]
    fn an_interrupt_line_is_translated_like_the_rest() {
        let mut d = pins();
        assert!(!super::emit(&d).unwrap().contains("fn irq"));
        d.irq = "count & 1".into();
        let logic = super::emit(&d).unwrap();
        assert!(logic.contains("\n    fn irq(&self) -> bool {\n        (self.count & 1u16) != 0\n    }\n"), "{logic}");
    }
}
