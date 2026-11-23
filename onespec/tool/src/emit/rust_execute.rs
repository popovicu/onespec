//! The `execute` module: `Machine::execute` and `Machine::step`, translated
//! from each instruction's semantics, and `Machine::interrupt`, from the
//! ISA's interrupt.
//!
//! Reads come from `self` (the state before the instruction) and register
//! and pc writes go to `next`, which replaces `self` at the end. Memory is
//! written directly; the checker guarantees nothing reads it afterwards.

use super::rust::{exact_uint, header, ident, pascal};
use super::rust_expr::{Code, Cx, Types, cast, helpers, instruction_name, signed};
use crate::sem::ast::Place;
use crate::sem::parse::{parse, parse_expr};
use crate::spec::{Format, Isa};
use std::fmt::Write;

pub fn emit(isa: &Isa) -> Result<String, String> {
    super::rust::check_names(isa)?;
    let ty = Types {
        w: exact_uint(isa.word_bits, "words")?,
        s: signed(isa.word_bits),
        a: exact_uint(isa.address_bits, "addresses")?,
    };
    let mut o = header(&isa.name, "execution: what each instruction does.");
    o += "use crate::insn::Insn;\nuse crate::machine::*;\n\n";
    let t = exact_uint(isa.insn_bits, "instructions")?;
    o += "/// Why execution stopped.\n#[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub enum Fault {\n";
    writeln!(o, "    /// The bits at `pc` are not an instruction.\n    Illegal {{ pc: {}, bits: {t} }},\n}}\n", ty.a)
        .unwrap();
    o += "impl Machine {\n";
    o += "    /// Fetches, decodes, and executes the instruction at `pc`.\n";
    o += "    pub fn step(&mut self, bus: &mut impl Bus) -> Result<Insn, Fault> {\n";
    o += "        let bits = fetch(self.pc, bus);\n";
    o += "        let insn = Insn::decode(bits).ok_or(Fault::Illegal { pc: self.pc, bits })?;\n";
    o += "        self.execute(insn, bus);\n        Ok(insn)\n    }\n\n";
    o += "    /// Executes one instruction.\n    #[allow(unused_variables)]\n";
    o += "    pub fn execute(&mut self, insn: Insn, bus: &mut impl Bus) {\n";
    o += "        let mut next = self.clone();\n        match insn {\n";
    for i in &isa.insns {
        let f = isa.format(&i.format).unwrap();
        let ops: Vec<String> = f.operands().map(|x| ident(&x.name)).collect();
        let pat =
            if ops.is_empty() { pascal(&i.name) } else { format!("{} {{ {} }}", pascal(&i.name), ops.join(", ")) };
        writeln!(o, "            Insn::{pat} => {{").unwrap();
        let body = parse(&i.semantics).map_err(|e| format!("instruction {}: {}", i.name, e.msg))?;
        let name = |n: &str| instruction_name(isa, f, &ty, n);
        let element = |_: &str, _: Code| -> Code { unreachable!("instruction semantics have no arrays") };
        let cx = Cx { ty: &ty, name: &name, element: &element };
        cx.block(&mut o, &body, 4, &|cx, place, value| assign(isa, f, cx, place, value));
        o += "            }\n";
    }
    o += "        }\n        *self = next;\n    }\n";
    o += &interrupt(isa, &ty)?;
    o += "}\n";
    o += &helpers(ty.w, ty.s, isa.word_bits);
    Ok(o)
}

/// `Machine::interrupt`: takes an interrupt if the ISA's `when` holds, and
/// says whether it did. A system calls it when a device asks for one.
fn interrupt(isa: &Isa, ty: &Types) -> Result<String, String> {
    let mut o = String::from("\n    /// Takes an interrupt, if the machine takes one now, and says whether it\n");
    o += "    /// did. Called before an instruction, when a device asks for one.\n";
    let Some(i) = &isa.interrupt else {
        o += "    /// This ISA takes no interrupts.\n    pub fn interrupt(&mut self) -> bool {\n        false\n    }\n";
        return Ok(o);
    };
    let none = Format { name: String::new(), doc: String::new(), fields: Vec::new() };
    let name = |n: &str| instruction_name(isa, &none, ty, n);
    let element = |_: &str, _: Code| -> Code { unreachable!("an interrupt has no arrays") };
    let cx = Cx { ty, name: &name, element: &element };
    let when = parse_expr(&i.when).map_err(|e| format!("interrupt: when: {}", e.msg))?;
    let then = parse(&i.then).map_err(|e| format!("interrupt: then: {}", e.msg))?;
    o += "    pub fn interrupt(&mut self) -> bool {\n";
    writeln!(o, "        if {} == 0 {{\n            return false;\n        }}", cx.expr(&when).atom()).unwrap();
    o += "        let mut next = self.clone();\n";
    cx.block(&mut o, &then, 2, &|cx, place, value| assign(isa, &none, cx, place, value));
    o += "        *self = next;\n        true\n    }\n";
    Ok(o)
}

/// How an instruction assigns: registers, state registers, and `pc` to
/// `next`, the state after the instruction, and memory directly through
/// the bus.
fn assign(isa: &Isa, format: &Format, cx: &Cx, place: &Place, value: Code) -> String {
    let ty = cx.ty;
    match place {
        Place::Name(n, _) if n == "pc" => format!("next.pc = {};", cast(value, ty.w, ty.a)),
        Place::Name(n, _) if isa.state.iter().any(|r| &r.name == n) => format!("next.{} = {};", ident(n), value.0),
        Place::Name(n, _) => {
            let file = format.fields.iter().find(|f| &f.name == n).and_then(|f| f.regfile.as_ref()).unwrap();
            format!("next.set_{file}({} as usize, {});", ident(n), value.0)
        }
        Place::Mem { bits, addr, .. } => format!("store{bits}({}, {}, bus);", cast(cx.expr(addr), ty.w, ty.a), value.0),
        Place::Index { .. } => unreachable!("instruction semantics have no arrays"),
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{reg, tiny};

    #[test]
    fn state_registers_live_in_the_machine() {
        let mut isa = tiny();
        isa.state = vec![reg("flag", 1)];
        isa.insns[0].semantics = "rd <- flag; flag <- rs; pc <- pc + 1".into();
        let execute = super::emit(&isa).unwrap();
        assert!(execute.contains("next.set_r(rd as usize, self.flag);"), "{execute}");
        assert!(execute.contains("next.flag = self.r[rs as usize];"), "{execute}");
        let machine = super::super::rust_machine::emit(&isa).unwrap();
        assert!(machine.contains("    /// A state register.\n    pub flag: u16,\n"), "{machine}");
        assert!(machine.contains("Machine { pc: 0, r: [0; 4], flag: 0x1 }"), "{machine}");
        assert!(machine.contains("out.push(format!(\"flag: {:#06x} vs {:#06x}\", self.flag, other.flag));"));
    }

    #[test]
    fn interrupts_are_translated_like_instructions() {
        let mut isa = tiny();
        assert!(
            super::emit(&isa).unwrap().contains("    pub fn interrupt(&mut self) -> bool {\n        false\n    }\n")
        );
        isa.state = vec![reg("ie", 0), reg("epc", 0)];
        let (when, then) = ("ie & 1".to_string(), "epc <- pc; ie <- 0; pc <- 0x10".to_string());
        isa.interrupt = Some(crate::spec::Interrupt { when, then, when_tree: None, then_tree: None });
        let execute = super::emit(&isa).unwrap();
        let want = "    pub fn interrupt(&mut self) -> bool {
        if (self.ie & 1u16) == 0 {
            return false;
        }
        let mut next = self.clone();
        next.epc = self.pc as u16;
        next.ie = 0u16;
        next.pc = 16u16 as u8;
        *self = next;
        true
    }
";
        assert!(execute.contains(want), "{execute}");
    }
}
