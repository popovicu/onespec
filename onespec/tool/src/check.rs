//! Every rule that makes a spec valid. Each rule reports all violations it
//! finds, as messages naming the offending item.

use crate::sem;
use crate::spec::{Isa, StateKind, placeholders};
use std::collections::HashSet;

pub fn check(isa: &Isa) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    check_sizes(isa, &mut errors);
    check_names(isa, &mut errors);
    check_regfiles(isa, &mut errors);
    check_register_names(isa, &mut errors);
    check_formats(isa, &mut errors);
    check_insns(isa, &mut errors);
    check_state(isa, &mut errors);
    // These only make sense once the structure above is sound.
    if errors.is_empty() {
        check_overlaps(isa, &mut errors);
        check_semantics(isa, &mut errors);
        check_interrupt(isa, &mut errors);
        check_osa(isa, &mut errors);
    }
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}

/// OSA's registers are distinct registers that can be written, and its
/// recipes are the ones OSA knows.
fn check_osa(isa: &Isa, errors: &mut Vec<String>) {
    let Some(osa) = &isa.osa else { return };
    let roles = osa.roles();
    for (n, (role, name)) in roles.iter().enumerate() {
        match isa.register(name) {
            None => errors.push(format!("osa: {role} register {name} does not exist")),
            Some((r, i)) if r.constants.iter().any(|c| c.index == i) => {
                errors.push(format!("osa: {role} register {name} is a constant"))
            }
            Some(reg) => {
                if let Some((other, _)) = roles[..n].iter().find(|(_, o)| isa.register(o) == Some(reg)) {
                    errors.push(format!("osa: {role} and {other} are the same register"));
                }
            }
        }
    }
    let recipes = osa.recipes.iter().map(|(n, t)| (n.as_str(), t.as_str()));
    errors.extend(onespec_osa::target::check(recipes, isa.word_bits).into_iter().map(|e| format!("osa: {e}")));
}

/// Words, addresses, and instructions are 8, 16, 32, or 64 bits wide, which
/// keeps every generated type a native one. Addresses are no wider than
/// words, because `pc` arithmetic happens in words.
fn check_sizes(isa: &Isa, errors: &mut Vec<String>) {
    if isa.address_bits > isa.word_bits {
        errors.push(format!("address_bits ({}) must not exceed word_bits ({})", isa.address_bits, isa.word_bits));
    }
    for (what, bits) in [("insn_bits", isa.insn_bits), ("word_bits", isa.word_bits), ("address_bits", isa.address_bits)]
    {
        if !matches!(bits, 8 | 16 | 32 | 64) {
            errors.push(format!("{what} is {bits}; it must be 8, 16, 32, or 64"));
        }
    }
}

/// Words the semantics language reserves; nothing in a spec may use them.
pub(crate) fn is_reserved(name: &str) -> bool {
    let mem = name.strip_prefix("mem").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    mem || matches!(name, "pc" | "if" | "else" | "let")
}

pub(crate) fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Every name is an identifier, is not reserved, and is unique among its
/// siblings.
fn check_names(isa: &Isa, errors: &mut Vec<String>) {
    let mut group = |what: &str, names: Vec<&str>| {
        let mut seen = HashSet::new();
        for name in names {
            if !is_identifier(name) {
                errors.push(format!("{what} name {name:?} is not an identifier"));
            } else if is_reserved(name) {
                errors.push(format!("{what} name {name:?} is reserved"));
            }
            if !seen.insert(name) {
                errors.push(format!("{what} name {name:?} is used more than once"));
            }
        }
    };
    group("ISA", vec![isa.name.as_str()]);
    group("register file", isa.regfiles.iter().map(|r| r.name.as_str()).collect());
    group("format", isa.formats.iter().map(|f| f.name.as_str()).collect());
    group("instruction", isa.insns.iter().map(|i| i.name.as_str()).collect());
    group("state register", isa.state.iter().map(|r| r.name.as_str()).collect());
    for f in &isa.formats {
        group(&format!("format {}: field", f.name), f.fields.iter().map(|x| x.name.as_str()).collect());
    }
}

/// State registers are word registers, named as fields of the generated
/// machine are, and semantics can tell them from
/// everything else they name: register files (beside which the machine
/// keeps them) and operand fields. Tests and reports can tell them from
/// registers.
fn check_state(isa: &Isa, errors: &mut Vec<String>) {
    for r in &isa.state {
        let mut err = |msg: String| errors.push(format!("state register {}: {msg}", r.name));
        if r.name.bytes().any(|b| b.is_ascii_uppercase()) {
            err("its name must be lower snake case, as the machine's fields are".into());
        }
        if r.kind != StateKind::Reg {
            err("is an array; an ISA's state is registers".into());
        }
        if !fits(r.reset, isa.word_bits) {
            err(format!("reset value {:#x} does not fit in a {}-bit word", r.reset, isa.word_bits));
        }
        if isa.regfiles.iter().any(|f| f.name == r.name) {
            err("has the name of a register file".into());
        }
        // Tests and reports name registers and state registers alike.
        if let Some((file, i)) = isa.register(&r.name) {
            err(format!("has the name of register {}{i}", file.name));
        }
        for f in isa.formats.iter().filter(|f| f.fields.iter().any(|x| x.name == r.name)) {
            err(format!("has the name of a field of format {}", f.name));
        }
    }
}

/// Whether `value` is representable in `bits` unsigned bits.
pub(crate) fn fits(value: u64, bits: u32) -> bool {
    bits >= 64 || value >> bits == 0
}

fn check_regfiles(isa: &Isa, errors: &mut Vec<String>) {
    for r in &isa.regfiles {
        let mut err = |msg: String| errors.push(format!("register file {}: {msg}", r.name));
        if r.count == 0 {
            err("has no registers".into());
        }
        if r.width != isa.word_bits {
            err(format!("width is {}; registers are one word ({} bits)", r.width, isa.word_bits));
        }
        if !r.aliases.is_empty() && r.aliases.len() != r.count as usize {
            err(format!("has {} aliases for {} registers; give one per register or none", r.aliases.len(), r.count));
        }
        let mut seen = HashSet::new();
        for c in &r.constants {
            if c.index >= r.count {
                err(format!("constant register {} does not exist", c.index));
            }
            if !fits(c.value, r.width) {
                err(format!("constant value {:#x} does not fit in {} bits", c.value, r.width));
            }
            if !seen.insert(c.index) {
                err(format!("register {} is declared constant more than once", c.index));
            }
        }
    }
}

/// Every register is named `<file><index>` and by its alias, if it has one.
/// All these names are unique across register files, so assembly and tests
/// can name any register unambiguously.
fn check_register_names(isa: &Isa, errors: &mut Vec<String>) {
    let mut seen: Vec<(String, String)> = Vec::new();
    for r in &isa.regfiles {
        for i in 0..r.count as usize {
            let register = format!("{}{i}", r.name);
            let mut names = vec![register.clone()];
            if let Some(alias) = r.aliases.get(i) {
                if !is_identifier(alias) {
                    errors.push(format!("register {register}: alias {alias:?} is not an identifier"));
                } else if is_reserved(alias) {
                    errors.push(format!("register {register}: alias {alias:?} is reserved"));
                }
                if *alias != register {
                    names.push(alias.clone());
                }
            }
            for name in names {
                match seen.iter().find(|(n, _)| *n == name) {
                    Some((_, other)) => {
                        errors.push(format!("register name {name} is used by both {other} and {register}"))
                    }
                    None => seen.push((name, register.clone())),
                }
            }
        }
    }
}

/// Fields fill the instruction exactly, and each field is exactly one of
/// fixed, register operand, or immediate operand.
fn check_formats(isa: &Isa, errors: &mut Vec<String>) {
    for f in &isa.formats {
        let mut err = |msg: String| errors.push(format!("format {}: {msg}", f.name));
        let total: u32 = f.fields.iter().map(|x| x.width).sum();
        if total != isa.insn_bits {
            err(format!("fields add up to {total} bits; instructions are {} bits", isa.insn_bits));
        }
        for x in &f.fields {
            let mut err = |msg: &str| err(format!("field {}: {msg}", x.name));
            if x.width == 0 {
                err("has zero width");
            }
            if x.fixed && (x.regfile.is_some() || x.signed) {
                err("a fixed field cannot also be a register or signed");
            }
            if !x.fixed && x.regfile.is_none() && x.width > isa.word_bits {
                err(&format!("an immediate of {} bits does not fit in a {}-bit word", x.width, isa.word_bits));
            }
            let Some(name) = &x.regfile else { continue };
            if x.signed {
                err("a register field cannot be signed");
            }
            match isa.regfiles.iter().find(|r| &r.name == name) {
                None => err(&format!("unknown register file {name:?}")),
                Some(r) if x.width < 64 && (1u64 << x.width) < r.count as u64 => {
                    err(&format!("{} bits cannot index the {} registers of {name}", x.width, r.count))
                }
                Some(_) => {}
            }
        }
    }
}

/// Each instruction binds exactly its format's fixed fields to values that
/// fit, and its assembly template names every operand exactly once.
fn check_insns(isa: &Isa, errors: &mut Vec<String>) {
    for i in &isa.insns {
        let mut err = |msg: String| errors.push(format!("instruction {}: {msg}", i.name));
        let Some(f) = isa.format(&i.format) else {
            err(format!("unknown format {:?}", i.format));
            continue;
        };
        for x in f.fields.iter().filter(|x| x.fixed) {
            match i.encoding.get(&x.name) {
                None => err(format!("encoding does not set fixed field {}", x.name)),
                Some(&v) if !fits(v, x.width) => err(format!("{} = {v:#x} does not fit in {} bits", x.name, x.width)),
                Some(_) => {}
            }
        }
        for name in i.encoding.keys() {
            if !f.fields.iter().any(|x| x.fixed && &x.name == name) {
                err(format!("encoding sets {name}, which is not a fixed field of format {}", f.name));
            }
        }
        let template = i.asm_template(f);
        if let Some(problem) = asm_problem(&template) {
            err(format!("asm: {problem}"));
        }
        match placeholders(&template) {
            Err(e) => err(format!("asm: {e}")),
            Ok(used) => {
                for x in f.operands() {
                    let n = used.iter().filter(|&&u| u == x.name).count();
                    if n != 1 {
                        err(format!("asm must use operand {{{}}} exactly once, not {n} times", x.name));
                    }
                }
                for u in used {
                    if !f.operands().any(|x| x.name == u) {
                        err(format!("asm uses {{{u}}}, which is not an operand of format {}", f.name));
                    }
                }
            }
        }
    }
}

/// What makes `template` impossible to assemble back, if anything: `#`,
/// `:`, and `=` mean comments, labels, and definitions, and a placeholder
/// must be a word of its
/// own (not `r{rs}`, `{imm}h`, or `-{imm}`) so the assembler can split it
/// out again.
fn asm_problem(template: &str) -> Option<String> {
    if let Some(c) = template.chars().find(|c| matches!(c, '#' | ':' | '=')) {
        return Some(format!("{c:?} is reserved for comments, labels, and definitions"));
    }
    let glued = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    for (i, _) in template.match_indices('{') {
        let close = i + template[i..].find('}')?;
        if glued(template[..i].chars().next_back()) || glued(template[close + 1..].chars().next()) {
            return Some(format!("{} must be separated from the text around it", &template[i..=close]));
        }
    }
    None
}

/// No instruction word decodes as two instructions. Two encodings overlap
/// when they agree on every bit both of them fix.
fn check_overlaps(isa: &Isa, errors: &mut Vec<String>) {
    let bits: Vec<_> = isa.insns.iter().filter_map(|i| Some((i, i.match_bits(isa.format(&i.format)?)))).collect();
    let digits = isa.insn_bits.div_ceil(4) as usize;
    for (n, (a, (ma, va))) in bits.iter().enumerate() {
        for (b, (mb, vb)) in &bits[n + 1..] {
            if (va ^ vb) & ma & mb == 0 {
                let word = va | vb;
                errors.push(format!(
                    "instructions {} and {} overlap: {word:#0w$x} decodes as both",
                    a.name,
                    b.name,
                    w = digits + 2
                ));
            }
        }
    }
}

fn check_semantics(isa: &Isa, errors: &mut Vec<String>) {
    for i in &isa.insns {
        let f = isa.format(&i.format).expect("formats were checked");
        let found = match sem::parse::parse(&i.semantics) {
            Err(e) => vec![e],
            Ok(body) => sem::check::check(&sem::check::Context::instruction(isa, f), &body),
        };
        for e in found {
            errors.push(format!("instruction {}: semantics: {}", i.name, e.render(&i.semantics)));
        }
    }
}

/// An interrupt's `when` is an expression and its `then` semantics, both
/// over `pc` and the state registers.
fn check_interrupt(isa: &Isa, errors: &mut Vec<String>) {
    let Some(i) = &isa.interrupt else { return };
    let context = sem::check::Context::interrupt(isa);
    let when = match sem::parse::parse_expr(&i.when) {
        Err(e) => vec![e],
        Ok(e) => sem::check::check_expr(&context, &e),
    };
    let then = match sem::parse::parse(&i.then) {
        Err(e) => vec![e],
        Ok(body) => sem::check::check(&context, &body),
    };
    errors.extend(when.iter().map(|e| format!("interrupt: when: {}", e.render(&i.when))));
    errors.extend(then.iter().map(|e| format!("interrupt: then: {}", e.render(&i.then))));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{reg, tiny, wide};

    /// Checks `isa` and expects exactly `expected` errors.
    fn expect(isa: Isa, expected: &[&str]) {
        let got = check(&isa).err().unwrap_or_default();
        assert_eq!(got, expected);
    }

    #[test]
    fn osa_registers_and_recipes() {
        let with = |f: &dyn Fn(&mut crate::spec::OsaTarget)| {
            let mut isa = wide();
            f(isa.osa.as_mut().unwrap());
            check(&isa).unwrap_err()
        };
        assert_eq!(with(&|o| o.sp = "x16".into()), ["osa: sp register x16 does not exist"]);
        assert_eq!(with(&|o| o.t = "x15".into()), ["osa: t register x15 is a constant"]);
        assert_eq!(with(&|o| o.b = "x1".into()), ["osa: b and a are the same register"]);
        let missing = with(&|o| drop(o.recipes.remove("eq")));
        assert_eq!(missing, ["osa: recipe eq is missing: a <- (a == b) ? 1 : 0"]);
    }

    #[test]
    fn shared_test_isas_are_valid() {
        expect(tiny(), &[]);
        expect(wide(), &[]);
    }

    #[test]
    fn sizes_are_native_widths() {
        let mut isa = wide();
        isa.insn_bits = 24;
        isa.address_bits = 12;
        let errors = check(&isa).unwrap_err();
        assert_eq!(
            errors[..2],
            ["insn_bits is 24; it must be 8, 16, 32, or 64", "address_bits is 12; it must be 8, 16, 32, or 64"]
        );
    }

    #[test]
    fn names_are_identifiers() {
        let mut isa = tiny();
        isa.insns[0].name = "1mov".into();
        isa.formats[0].fields[1].name = "r-d".into();
        expect(
            isa,
            &["instruction name \"1mov\" is not an identifier", "format A: field name \"r-d\" is not an identifier"],
        );
    }

    #[test]
    fn reserved_names_are_rejected() {
        let mut isa = wide();
        isa.regfiles[1].aliases[0] = "pc".into();
        isa.insns[0].name = "mem8".into();
        isa.formats[0].fields[1].name = "let".into();
        expect(
            isa,
            &[
                "instruction name \"mem8\" is reserved",
                "format R: field name \"let\" is reserved",
                "register f0: alias \"pc\" is reserved",
            ],
        );
    }

    #[test]
    fn regfile_shape() {
        let mut isa = wide();
        isa.regfiles[0].count = 0;
        isa.regfiles[1].width = 64;
        isa.regfiles[1].aliases.pop();
        expect(
            isa,
            &[
                "register file x: has no registers",
                "register file x: constant register 15 does not exist",
                "register file f: width is 64; registers are one word (32 bits)",
                "register file f: has 2 aliases for 3 registers; give one per register or none",
            ],
        );
    }

    #[test]
    fn state_registers_stand_apart() {
        let mut isa = tiny();
        let mut log = reg("log", 0);
        log.kind = StateKind::Array;
        isa.state = vec![reg("ie", 0x1_0000), reg("r", 0), reg("rd", 0), log, reg("ie", 0)];
        expect(
            isa,
            &[
                "state register name \"ie\" is used more than once",
                "state register ie: reset value 0x10000 does not fit in a 16-bit word",
                "state register r: has the name of a register file",
                "state register rd: has the name of a field of format A",
                "state register log: is an array; an ISA's state is registers",
            ],
        );
    }

    #[test]
    fn state_register_names_are_lower_snake_case() {
        let mut isa = tiny();
        isa.state = vec![reg("Mark", 0), reg("ie_2", 0)];
        expect(isa, &["state register Mark: its name must be lower snake case, as the machine's fields are"]);
    }

    #[test]
    fn state_registers_are_not_named_like_registers() {
        let mut isa = wide();
        isa.state.push(reg("x3", 0));
        isa.state.push(reg("fa", 0));
        expect(
            isa,
            &["state register x3: has the name of register x3", "state register fa: has the name of register f0"],
        );
    }

    #[test]
    fn semantics_read_and_assign_state_registers() {
        let mut isa = tiny();
        isa.state = vec![reg("flag", 1)];
        isa.insns[0].semantics = "rd <- flag; flag <- rs; pc <- pc + 1".into();
        expect(isa, &[]);
    }

    #[test]
    fn interrupts_see_pc_and_state_registers() {
        let mut isa = tiny();
        isa.state = vec![reg("ie", 0), reg("epc", 0)];
        let interrupt = |when: &str, then: &str| crate::spec::Interrupt {
            when: when.into(),
            then: then.into(),
            when_tree: None,
            then_tree: None,
        };
        isa.interrupt = Some(interrupt("ie & 1", "epc <- pc; ie <- 0; pc <- 0x10"));
        expect(isa.clone(), &[]);
        isa.interrupt = Some(interrupt("rd", "ie <- mem8[0]"));
        let errors = check(&isa).unwrap_err();
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors[0].starts_with("interrupt: when: unknown name rd"), "{}", errors[0]);
        assert!(errors[1].starts_with("interrupt: then: memory cannot be used here"), "{}", errors[1]);
        assert!(errors[2].starts_with("interrupt: then: pc is not assigned on every path"), "{}", errors[2]);
    }

    #[test]
    fn register_names_are_unique_across_files() {
        let mut isa = wide();
        isa.regfiles[1].aliases = vec!["x3".into(), "f2".into(), "f1".into()];
        expect(
            isa,
            &[
                "register name x3 is used by both x3 and f0",
                "register name f2 is used by both f1 and f2",
                "register name f1 is used by both f1 and f2",
            ],
        );
    }

    #[test]
    fn addresses_are_no_wider_than_words() {
        let mut isa = tiny();
        isa.address_bits = 32;
        expect(isa, &["address_bits (32) must not exceed word_bits (16)"]);
    }

    #[test]
    fn regfile_constants() {
        let mut isa = wide();
        isa.regfiles[0].constants[0].value = 0x1_0000_0000;
        let c = isa.regfiles[0].constants[0].clone();
        isa.regfiles[0].constants.push(c);
        expect(
            isa,
            &[
                "register file x: constant value 0x100000000 does not fit in 32 bits",
                "register file x: constant value 0x100000000 does not fit in 32 bits",
                "register file x: register 15 is declared constant more than once",
            ],
        );
    }

    #[test]
    fn fields_fill_the_instruction() {
        let mut isa = tiny();
        isa.formats[0].fields[0].width = 5;
        expect(isa, &["format A: fields add up to 9 bits; instructions are 8 bits"]);
    }

    #[test]
    fn field_kinds_are_exclusive() {
        let mut isa = wide();
        let fields = &mut isa.formats[1].fields; // FX: op, fd, fs, xs, imm
        fields[0].signed = true;
        fields[1].signed = true;
        fields[2].regfile = Some("q".into());
        expect(
            isa,
            &[
                "format FX: field op: a fixed field cannot also be a register or signed",
                "format FX: field fd: a register field cannot be signed",
                "format FX: field fs: unknown register file \"q\"",
            ],
        );
    }

    #[test]
    fn immediates_fit_in_a_word() {
        let mut isa = wide();
        isa.word_bits = 16;
        isa.address_bits = 16;
        for r in &mut isa.regfiles {
            r.width = 16;
        }
        isa.regfiles[0].constants[0].value = 0xFFFF;
        expect(
            isa,
            &[
                "format FX: field imm: an immediate of 18 bits does not fit in a 16-bit word",
                "format S: field off: an immediate of 18 bits does not fit in a 16-bit word",
                "format B: field off: an immediate of 18 bits does not fit in a 16-bit word",
                "format U: field imm: an immediate of 22 bits does not fit in a 16-bit word",
                "format JL: field off: an immediate of 22 bits does not fit in a 16-bit word",
                "format JA: field target: an immediate of 26 bits does not fit in a 16-bit word",
            ],
        );
    }

    #[test]
    fn register_fields_reach_every_register() {
        let mut isa = tiny();
        isa.regfiles[0].count = 5;
        expect(
            isa,
            &[
                "format A: field rd: 2 bits cannot index the 5 registers of r",
                "format A: field rs: 2 bits cannot index the 5 registers of r",
            ],
        );
    }

    #[test]
    fn insn_format_exists() {
        let mut isa = tiny();
        isa.insns[0].format = "Q".into();
        expect(isa, &["instruction mov: unknown format \"Q\""]);
    }

    #[test]
    fn insn_encoding_binds_exactly_the_fixed_fields() {
        let mut isa = wide();
        let add = &mut isa.insns[0]; // R: op, fn, sub are fixed
        add.encoding.remove("sub");
        add.encoding.insert("rd".into(), 1);
        add.encoding.insert("op".into(), 64);
        expect(
            isa,
            &[
                "instruction add: op = 0x40 does not fit in 6 bits",
                "instruction add: encoding does not set fixed field sub",
                "instruction add: encoding sets rd, which is not a fixed field of format R",
            ],
        );
    }

    #[test]
    fn semantics_errors_point_into_the_source() {
        let mut isa = tiny();
        isa.insns[0].semantics = "rd <- q; pc <- pc + 1".into();
        isa.insns[1].semantics = "rd <- ; pc <- pc + 1".into();
        expect(
            isa,
            &[
                "instruction mov: semantics: unknown name q\n    rd <- q; pc <- pc + 1\n          ^",
                "instruction add: semantics: expected an expression, found ';'\n    rd <- ; pc <- pc + 1\n          ^",
            ],
        );
    }

    #[test]
    fn asm_uses_every_operand_once() {
        let mut isa = wide();
        isa.insns[0].custom_asm = Some("add {rd}, {rd}, {op}".into());
        isa.insns[1].custom_asm = Some("sltu {rd".into());
        expect(
            isa,
            &[
                "instruction add: asm must use operand {rd} exactly once, not 2 times",
                "instruction add: asm must use operand {rs1} exactly once, not 0 times",
                "instruction add: asm must use operand {rs2} exactly once, not 0 times",
                "instruction add: asm uses {op}, which is not an operand of format R",
                "instruction sltu: asm: unmatched '{' in \"sltu {rd\"",
            ],
        );
    }

    #[test]
    fn encodings_do_not_overlap_within_a_format() {
        let mut isa = tiny();
        isa.insns[1].encoding.insert("op".into(), 0);
        expect(isa, &["instructions mov and add overlap: 0x00 decodes as both"]);
    }

    #[test]
    fn encodings_do_not_overlap_across_formats() {
        let mut isa = wide();
        // blt fixes only op; add and the other R instructions fix op, fn, and sub.
        isa.insns[6].encoding.insert("op".into(), 0);
        let errors = check(&isa).unwrap_err();
        assert_eq!(errors.len(), 10, "{errors:?}");
        assert_eq!(errors[0], "instructions add and blt overlap: 0x00000040 decodes as both");
        assert_eq!(errors[2], "instructions blt and sub overlap: 0x00000042 decodes as both");
    }

    #[test]
    fn asm_templates_can_be_assembled_back() {
        let mut isa = tiny();
        isa.insns[0].custom_asm = Some("mov {rd}, #{rs}".into());
        isa.insns[1].custom_asm = Some("add r{rd}, {rs}".into());
        expect(
            isa,
            &[
                "instruction mov: asm: '#' is reserved for comments, labels, and definitions",
                "instruction add: asm: {rd} must be separated from the text around it",
            ],
        );
        for ok in ["add {rd}, ({rs})", "add [{rd}+{rs}]", "add {rd},{rs}"] {
            assert_eq!(asm_problem(ok), None, "{ok}");
        }
        for bad in ["add {rd}h, {rs}", "add {rd}, -{rs}", "add {rd}.{rs}", "l: add", "a = {rd}"] {
            assert!(asm_problem(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn mem_without_digits_is_not_reserved() {
        assert!(!is_reserved("mem"));
        assert!(!is_reserved("memx"));
        assert!(is_reserved("mem16"));
    }

    #[test]
    fn names_are_unique_among_siblings() {
        let mut isa = wide();
        isa.insns[1].name = "add".into();
        isa.regfiles[1].aliases[1] = "fa".into();
        isa.formats[1].name = "R".into();
        expect(
            isa,
            &[
                "format name \"R\" is used more than once",
                "instruction name \"add\" is used more than once",
                "register name fa is used by both f0 and f1",
                "instruction fadd: unknown format \"FX\"",
            ],
        );
    }
}
