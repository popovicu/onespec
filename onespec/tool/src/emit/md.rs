//! The reference document: a Markdown rendering of the spec.

use crate::spec::{Endian, Field, Format, Insn, Isa};
use std::fmt::Write;

pub fn emit(isa: &Isa) -> String {
    let mut out = String::new();
    let o = &mut out;
    line(o, &format!("# {}\n", isa.name));
    para(o, &isa.doc);
    line(o, "| Property | Value |\n| --- | --- |");
    line(o, &format!("| Instruction width | {} bits |", isa.insn_bits));
    line(o, &format!("| Word width | {} bits |", isa.word_bits));
    line(o, &format!("| Address width | {} bits |", isa.address_bits));
    let endian = match isa.endian {
        Endian::Little => "little",
        Endian::Big => "big",
    };
    line(o, &format!("| Byte order | {endian} endian |\n"));
    line(o, "## Registers\n");
    for r in &isa.regfiles {
        line(o, &format!("### {}\n", r.name));
        para(o, &r.doc);
        line(o, &format!("{} registers of {} bits.\n", r.count, r.width));
        line(o, "| Register | Alias | Note |\n| --- | --- | --- |");
        for n in 0..r.count {
            let alias = r.aliases.get(n as usize).map_or(String::new(), |a| format!("`{a}`"));
            let note =
                r.constants.iter().find(|c| c.index == n).map_or(String::new(), |c| format!("always {:#x}", c.value));
            line(o, &format!("| `{}{n}` | {alias} | {note} |", r.name));
        }
        line(o, "");
    }
    if !isa.state.is_empty() {
        line(o, "### State\n");
        line(o, "Registers outside the register files, which semantics name directly.\n");
        line(o, "| Register | Reset |\n| --- | --- |");
        for r in &isa.state {
            line(o, &format!("| `{}` | {:#x} |", r.name, r.reset));
        }
        line(o, "");
    }
    line(o, "## Formats\n");
    for f in &isa.formats {
        line(o, &format!("### {}\n", f.name));
        para(o, &f.doc);
        layout_table(o, f, |x| format!("`{}`", x.name), kind);
    }
    if let Some(i) = &isa.interrupt {
        line(o, "## Interrupts\n");
        line(o, "Before each instruction, if a device's interrupt line is high and");
        line(o, &format!("`{}` holds, the machine does this, then goes on at the `pc` it sets:\n", i.when));
        line(o, &format!("```\n{}\n```\n", i.then));
    }
    line(o, "## Instructions\n");
    line(o, "| Instruction | Format | Assembly |\n| --- | --- | --- |");
    for i in &isa.insns {
        let f = isa.format(&i.format).unwrap();
        line(o, &format!("| [`{0}`](#{0}) | {1} | `{2}` |", i.name, f.name, i.asm_template(f)));
    }
    line(o, "");
    for i in &isa.insns {
        insn(o, isa, i);
    }
    out
}

fn insn(o: &mut String, isa: &Isa, i: &Insn) {
    let f = isa.format(&i.format).unwrap();
    line(o, &format!("### {}\n", i.name));
    para(o, &i.doc);
    line(o, &format!("```\n{}\n```\n", i.asm_template(f)));
    layout_table(
        o,
        f,
        |x| format!("`{}`", x.name),
        |x| match i.encoding.get(&x.name) {
            Some(&v) => format!("`{:0w$b}`", v, w = x.width as usize),
            None => String::new(),
        },
    );
    line(o, &format!("```\n{}\n```\n", i.semantics));
}

/// A table with one column per field, headed by its bit range.
fn layout_table(o: &mut String, f: &Format, row1: impl Fn(&Field) -> String, row2: impl Fn(&Field) -> String) {
    let layout = f.layout();
    let cells =
        |g: &dyn Fn(&Field, u32) -> String| layout.iter().map(|(x, lsb)| g(x, *lsb)).collect::<Vec<_>>().join(" | ");
    line(o, &format!("| {} |", cells(&|x, lsb| bits(lsb + x.width - 1, lsb))));
    line(o, &format!("|{}", " --- |".repeat(layout.len())));
    line(o, &format!("| {} |", cells(&|x, _| row1(x))));
    line(o, &format!("| {} |\n", cells(&|x, _| row2(x))));
}

fn bits(hi: u32, lo: u32) -> String {
    if hi == lo { format!("{hi}") } else { format!("{hi}–{lo}") }
}

fn kind(x: &Field) -> String {
    match (&x.regfile, x.fixed, x.signed) {
        (Some(r), _, _) => format!("register in {r}"),
        (None, true, _) => "fixed".into(),
        (None, false, true) => "signed immediate".into(),
        (None, false, false) => "immediate".into(),
    }
}

fn line(o: &mut String, s: &str) {
    writeln!(o, "{s}").unwrap();
}

/// A paragraph, or nothing for empty text.
fn para(o: &mut String, s: &str) {
    if !s.is_empty() {
        line(o, &format!("{s}\n"));
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{reg, tiny};

    #[test]
    fn lists_state_registers() {
        let mut isa = tiny();
        assert!(!super::emit(&isa).contains("### State"));
        isa.state = vec![reg("flag", 1)];
        assert!(super::emit(&isa).contains("| Register | Reset |\n| --- | --- |\n| `flag` | 0x1 |\n"));
    }

    #[test]
    fn says_how_interrupts_are_taken() {
        let mut isa = tiny();
        let (when, then) = ("flag".to_string(), "flag <- 0; pc <- 8".to_string());
        isa.interrupt = Some(crate::spec::Interrupt { when, then, when_tree: None, then_tree: None });
        let md = super::emit(&isa);
        assert!(md.contains("## Interrupts\n\nBefore each instruction, if a device's interrupt line is high and\n"));
        assert!(md.contains("`flag` holds, the machine does this, then goes on at the `pc` it sets:\n\n"));
        assert!(md.contains("```\nflag <- 0; pc <- 8\n```\n\n## Instructions"));
    }
}
