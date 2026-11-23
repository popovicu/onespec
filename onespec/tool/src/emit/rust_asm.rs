//! The `asm` module: assembly text to instructions. Each instruction's
//! template becomes a row of `TEMPLATES`; one fixed matcher walks them.

use super::rust::{exact_uint, header, ident, pascal, uint};
use super::rust_disasm::names_const;
use crate::sem::{labels::label, parse::parse};
use crate::spec::{Endian, Isa, placeholders};
use std::fmt::Write;

/// Splits a template the way the generated `words` function splits a line:
/// words and numbers, and single punctuation characters.
pub fn words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '{' | '}') || (c == '-' && word.is_empty()) {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        if !c.is_whitespace() {
            out.push(c.to_string());
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

pub fn emit(isa: &Isa) -> Result<String, String> {
    super::rust::check_names(isa)?;
    let a = exact_uint(isa.address_bits, "addresses")?;
    let mut o = header(&isa.name, "assembly: text to instructions.");
    let names: Vec<String> = isa.regfiles.iter().map(names_const).collect();
    writeln!(o, "use crate::disasm::{{{}}};\nuse crate::insn::Insn;\nuse alloc::vec::Vec;\n", names.join(", "))
        .unwrap();
    o += "/// Why a line did not assemble.\n#[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub enum AsmError {\n";
    o += "    /// No instruction has this mnemonic.\n    UnknownInstruction,\n";
    o += "    /// The operands do not match the instruction's template.\n    Syntax,\n";
    o += "    UnknownRegister,\n    BadNumber,\n    /// A number does not fit its field.\n    OutOfRange,\n";
    o += "    /// A name that is neither a label nor a definition.\n    UnknownName,\n";
    o += "    /// A label or definition with a name already in use.\n    DuplicateName,\n";
    o += "    /// A jump target is not a whole number of steps away.\n    Misaligned,\n";
    o += "    /// The instruction or data does not fit in the address space.\n    TooLong,\n";
    o += "    /// A directive other than `.byte`, `.word`, `.ascii`, and `.zero`.\n    UnknownDirective,\n";
    o += "    /// A malformed `.ascii` string.\n    BadString,\n}\n\n";
    o += "/// A piece of a template: literal text, or the next operand.\nenum Piece {\n    Lit(&'static str),\n    Operand,\n}\n\n";
    let mut most = 0;
    let mut rows = String::new();
    let mut builds = String::new();
    for (n, i) in isa.insns.iter().enumerate() {
        let f = isa.format(&i.format).unwrap();
        let body = parse(&i.semantics).map_err(|e| e.msg)?;
        let template = i.asm_template(f);
        let order = placeholders(&template)?;
        most = most.max(order.len());
        let pieces: Vec<String> = words(&template)
            .iter()
            .map(|w| if w.starts_with('{') { "Piece::Operand".into() } else { format!("Piece::Lit({w:?})") })
            .collect();
        writeln!(rows, "    &[{}],", pieces.join(", ")).unwrap();
        let fields: Vec<String> = f
            .operands()
            .map(|x| {
                let k = order.iter().position(|p| *p == x.name).unwrap();
                let value = match &x.regfile {
                    Some(file) => {
                        let r = isa.regfiles.iter().find(|r| &r.name == file).unwrap();
                        format!("reg(&{}, {file:?}, ops[{k}])?", names_const(r))
                    }
                    None => match label(&body, &x.name) {
                        Some(l) => format!(
                            "target(ops[{k}], {}, {}, {}, {}, pc, symbols)?",
                            x.width, x.signed, l.relative, l.shift
                        ),
                        None => format!("immediate(ops[{k}], {}, {}, symbols)?", x.width, x.signed),
                    },
                };
                format!("{}: {value} as {}", ident(&x.name), uint(x.width))
            })
            .collect();
        let build = if fields.is_empty() {
            pascal(&i.name)
        } else {
            format!("{} {{ {} }}", pascal(&i.name), fields.join(", "))
        };
        writeln!(builds, "        {n} => Insn::{build},").unwrap();
    }
    writeln!(
        o,
        "/// Each instruction's template, in `Insn` order.\nconst TEMPLATES: [&[Piece]; {}] = [\n{rows}];\n",
        isa.insns.len()
    )
    .unwrap();
    o += "/// Assembles one line holding one instruction, without symbols.\n";
    o += "pub fn assemble_line(text: &str) -> Result<Insn, AsmError> {\n    assemble_at(text, 0, &|_| None)\n}\n\n";
    o += "/// Assembles one instruction at address `pc`, looking up labels and\n";
    o += "/// definitions with `symbols`.\n";
    o += "/// Tries every template, so several instructions may share a mnemonic.\n";
    writeln!(
        o,
        "pub fn assemble_at(text: &str, pc: {a}, symbols: &dyn Fn(&str) -> Option<i128>) -> Result<Insn, AsmError> {{"
    )
    .unwrap();
    o += "    let mut error = AsmError::UnknownInstruction;\n    for (n, template) in TEMPLATES.iter().enumerate() {\n";
    writeln!(o, "        let mut ops = [\"\"; {most}];").unwrap();
    o += "        match fill(text, template, &mut ops) {\n            Ok(()) => match build(n, &ops, pc, symbols) {\n";
    o += "                Ok(insn) => return Ok(insn),\n";
    o += "                // Report the first template's complaint about its operands.\n";
    o += "                Err(e) if matches!(error, AsmError::UnknownInstruction | AsmError::Syntax) => error = e,\n";
    o += "                Err(_) => {}\n            },\n";
    o += "            Err(true) if error == AsmError::UnknownInstruction => error = AsmError::Syntax,\n            Err(_) => {}\n        }\n    }\n    Err(error)\n}\n\n";
    o += "#[allow(unused_variables)]\n";
    writeln!(o, "fn build(n: usize, ops: &[&str; {most}], pc: {a}, symbols: &dyn Fn(&str) -> Option<i128>) -> Result<Insn, AsmError> {{").unwrap();
    writeln!(o, "    Ok(match n {{\n{builds}        _ => unreachable!(),\n    }})\n}}").unwrap();
    let bytes = isa.insn_bits / 8;
    let order = match isa.endian {
        Endian::Little => "to_le_bytes",
        Endian::Big => "to_be_bytes",
    };
    let w = exact_uint(isa.word_bits, "words")?;
    o += &PROGRAM
        .replace("ADDR", a)
        .replace("BYTES", &bytes.to_string())
        .replace("ORDER", order)
        .replace("WTYPE", w)
        .replace("WBITS", &isa.word_bits.to_string());
    o += RUNTIME;
    Ok(o)
}

/// The two-pass program assembler. ADDR, BYTES, ORDER, WTYPE (the word
/// type), and WBITS are filled in.
const PROGRAM: &str = r#"
/// Assembles a program. Each line holds an instruction or data, a `name:`
/// label (optionally followed by either), or a definition `NAME = value`;
/// `#` starts a comment. Data is `.byte` or `.word` values, separated by
/// commas; `.ascii "text"`; or `.zero N`, N zero bytes. Returns the bytes,
/// or a 1-based line number and the error.
pub fn assemble(source: &str) -> Result<Vec<u8>, (usize, AsmError)> {
    // First pass: the address of every label and the value of every
    // definition. A definition may use the definitions before it.
    let mut symbols: Vec<(&str, i128)> = Vec::new();
    let (mut pc, mut full): (ADDR, bool) = (0, false);
    for (n, line) in source.lines().enumerate() {
        let (name, value) = match parse_line(line) {
            Line::Define(name, text) => (name, value(text, &|s| find(&symbols, s)).map_err(|e| (n + 1, e))?.0),
            Line::Code(label, text) => {
                let here = pc;
                let size = match text {
                    "" => 0,
                    _ if text.starts_with('.') => data_size(text, &|s| find(&symbols, s)).map_err(|e| (n + 1, e))?,
                    _ => BYTES,
                };
                if size > 0 {
                    // Every instruction and datum lies wholly in the address space.
                    let end = here as u128 + size;
                    if full || end > ADDR::MAX as u128 + 1 {
                        return Err((n + 1, AsmError::TooLong));
                    }
                    (pc, full) = (end as ADDR, end == ADDR::MAX as u128 + 1);
                }
                match label {
                    Some(label) => (label, here as i128),
                    None => continue,
                }
            }
        };
        if find(&symbols, name).is_some() {
            return Err((n + 1, AsmError::DuplicateName));
        }
        symbols.push((name, value));
    }
    // Second pass: the instructions and data.
    let (mut bytes, mut pc): (Vec<u8>, ADDR) = (Vec::new(), 0);
    for (n, line) in source.lines().enumerate() {
        if let Line::Code(_, text) = parse_line(line) {
            if text.starts_with('.') {
                let data = data(text, &|s| find(&symbols, s)).map_err(|e| (n + 1, e))?;
                pc = pc.wrapping_add(data.len() as ADDR);
                bytes.extend(data);
            } else if !text.is_empty() {
                let insn = assemble_at(text, pc, &|s| find(&symbols, s)).map_err(|e| (n + 1, e))?;
                bytes.extend_from_slice(&insn.encode().ORDER());
                pc = pc.wrapping_add(BYTES);
            }
        }
    }
    Ok(bytes)
}

/// What a line of a program holds.
enum Line<'a> {
    /// `NAME = value`.
    Define(&'a str, &'a str),
    /// An optional `name:` label, then an instruction, data, or nothing.
    Code(Option<&'a str>, &'a str),
}

fn parse_line(line: &str) -> Line<'_> {
    // A `#` starts a comment, except inside a string, where `\` escapes
    // the character after it.
    let (mut quoted, mut escaped) = (false, false);
    let end = line.char_indices().find(|&(_, c)| {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
        c == '#' && !quoted
    });
    let code = line[..end.map_or(line.len(), |(i, _)| i)].trim();
    if let Some((name, text)) = code.split_once('=') {
        if is_name(name.trim()) {
            return Line::Define(name.trim(), text.trim());
        }
    }
    match code.split_once(':') {
        Some((label, rest)) if is_name(label.trim()) => Line::Code(Some(label.trim()), rest.trim()),
        _ => Line::Code(None, code),
    }
}

/// The bytes a data line holds: `.byte`, `.word`, `.ascii`, or `.zero`.
fn data(text: &str, symbols: &dyn Fn(&str) -> Option<i128>) -> Result<Vec<u8>, AsmError> {
    let (directive, operands) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let values = || operands.split(',').map(|v| value(v, symbols).map(|(v, _)| v));
    // A value fits if it fits as either a signed or an unsigned number.
    let fits = |v: i128, bits: u32| fit(v, bits, v < 0);
    match directive {
        ".byte" => values().map(|v| fits(v?, 8).map(|b| b as u8)).collect(),
        ".word" => {
            let mut out = Vec::new();
            for v in values() {
                out.extend_from_slice(&(fits(v?, WBITS)? as WTYPE).ORDER());
            }
            Ok(out)
        }
        ".ascii" => string(operands.trim()),
        ".zero" => match value(operands, symbols)?.0 {
            n @ 0..=0xFFFF_FFFF => Ok(alloc::vec![0; n as usize]),
            _ => Err(AsmError::OutOfRange),
        },
        _ => Err(AsmError::UnknownDirective),
    }
}

/// How many bytes a data line holds, before every label is known.
fn data_size(text: &str, symbols: &dyn Fn(&str) -> Option<i128>) -> Result<u128, AsmError> {
    let (directive, operands) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let count = operands.split(',').count() as u128;
    match directive {
        ".byte" => Ok(count),
        ".word" => Ok(count * (WBITS / 8)),
        _ => data(text, symbols).map(|d| d.len() as u128),
    }
}

/// The bytes of a quoted string, with the escapes `\n \t \r \0 \\ \"`.
fn string(text: &str) -> Result<Vec<u8>, AsmError> {
    let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).ok_or(AsmError::BadString)?;
    let (mut out, mut chars) = (Vec::new(), inner.chars());
    while let Some(c) = chars.next() {
        let c = match c {
            '"' => return Err(AsmError::BadString),
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some('r') => '\r',
                Some('0') => '\0',
                Some(c @ ('\\' | '"')) => c,
                _ => return Err(AsmError::BadString),
            },
            c => c,
        };
        let mut buf = [0; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }
    Ok(out)
}

fn find(symbols: &[(&str, i128)], name: &str) -> Option<i128> {
    symbols.iter().find(|(s, _)| *s == name).map(|(_, v)| *v)
}

fn is_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// An operand of a field the semantics jump by. A plain number is the
/// field's value; an operand naming a symbol is an address, made relative
/// to `pc` if the jump is, and divided by `1 << shift`.
#[allow(dead_code)]
fn target(text: &str, bits: u32, signed: bool, relative: bool, shift: u32, pc: ADDR, symbols: &dyn Fn(&str) -> Option<i128>) -> Result<u64, AsmError> {
    let (v, named) = value(text, symbols)?;
    if !named {
        return fit(v, bits, signed);
    }
    let distance = if relative { v - pc as i128 } else { v };
    if distance & ((1 << shift) - 1) != 0 {
        return Err(AsmError::Misaligned);
    }
    fit(distance >> shift, bits, signed)
}
"#;

/// Template matching and operand parsing; the same for every ISA.
const RUNTIME: &str = r#"
/// Fills `ops` with the operand texts of `text` if it has the template's
/// shape: an operand runs up to the template's next literal. On failure,
/// says whether at least the mnemonic matched.
fn fill<'a>(text: &'a str, template: &[Piece], ops: &mut [&'a str]) -> Result<(), bool> {
    let words: Vec<(usize, &str)> = words(text).collect();
    let (mut w, mut k) = (0, 0);
    for (i, piece) in template.iter().enumerate() {
        let end = match (piece, template.get(i + 1)) {
            (Piece::Lit(l), _) if words.get(w).map(|x| x.1) == Some(*l) => {
                w += 1;
                continue;
            }
            (Piece::Lit(_), _) => return Err(i > 0),
            (Piece::Operand, Some(Piece::Lit(l))) => words[w..].iter().position(|x| x.1 == *l).map_or(words.len(), |p| w + p),
            (Piece::Operand, Some(Piece::Operand)) => w + 1,
            (Piece::Operand, None) => words.len(),
        };
        if end <= w || end > words.len() {
            return Err(true);
        }
        let (start, (last, word)) = (words[w].0, words[end - 1]);
        ops[k] = &text[start..last + word.len()];
        k += 1;
        w = end;
    }
    if w < words.len() { Err(true) } else { Ok(()) }
}

/// Words and numbers (a `-` may start one), and single punctuation
/// characters, each with its offset in `text`.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut rest = text;
    core::iter::from_fn(move || {
        rest = rest.trim_start();
        let first = rest.chars().next()?;
        let wordy = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
        let len = if wordy(first) || first == '-' {
            first.len_utf8() + rest[first.len_utf8()..].find(|c: char| !wordy(c)).unwrap_or(rest.len() - first.len_utf8())
        } else {
            first.len_utf8()
        };
        let at = text.len() - rest.len();
        let (word, tail) = rest.split_at(len);
        rest = tail;
        Some((at, word))
    })
}

/// A register by name: its alias, or `<file><index>`.
#[allow(dead_code)]
fn reg(names: &[&str], file: &str, text: &str) -> Result<u64, AsmError> {
    if let Some(i) = names.iter().position(|n| *n == text) {
        return Ok(i as u64);
    }
    let index = text.strip_prefix(file).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    match index.and_then(|n| n.parse::<usize>().ok()) {
        Some(i) if i < names.len() => Ok(i as u64),
        _ => Err(AsmError::UnknownRegister),
    }
}

/// An immediate operand that fits a `bits`-wide field, as the field's bits.
#[allow(dead_code)]
fn immediate(text: &str, bits: u32, signed: bool, symbols: &dyn Fn(&str) -> Option<i128>) -> Result<u64, AsmError> {
    fit(value(text, symbols)?.0, bits, signed)
}

/// The value of an operand, and whether it names a symbol: numbers and
/// names, each optionally negated, joined by `+ - & | << >>` and evaluated
/// left to right.
fn value(text: &str, symbols: &dyn Fn(&str) -> Option<i128>) -> Result<(i128, bool), AsmError> {
    let (mut rest, mut total, mut op, mut named) = (text.trim(), 0i128, "+", false);
    loop {
        let negative = rest.starts_with('-');
        rest = rest.trim_start_matches('-').trim_start();
        let len = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
        let (word, tail) = rest.split_at(len);
        let term = if word.starts_with(|c: char| c.is_ascii_digit()) {
            number(word)?
        } else if word.is_empty() {
            return Err(AsmError::BadNumber);
        } else {
            named = true;
            symbols(word).ok_or(AsmError::UnknownName)?
        };
        let term = if negative { -term } else { term };
        total = match op {
            "+" => total + term,
            "-" => total - term,
            "&" => total & term,
            "|" => total | term,
            _ if !(0..64).contains(&term) => return Err(AsmError::OutOfRange),
            "<<" => total << term,
            _ => total >> term,
        };
        rest = tail.trim_start();
        if rest.is_empty() {
            return Ok((total, named));
        }
        op = ["<<", ">>", "+", "-", "&", "|"].into_iter().find(|o| rest.starts_with(o)).ok_or(AsmError::BadNumber)?;
        rest = rest[op.len()..].trim_start();
    }
}

/// A decimal, `0x` hex, or `0b` binary number.
fn number(word: &str) -> Result<i128, AsmError> {
    let (digits, radix) = match word.get(..2) {
        Some("0x") => (&word[2..], 16),
        Some("0b") => (&word[2..], 2),
        _ => (word, 10),
    };
    u64::from_str_radix(digits, radix).map(i128::from).map_err(|_| AsmError::BadNumber)
}

/// `v` as the raw bits of a `bits`-wide field, if it fits.
fn fit(v: i128, bits: u32, signed: bool) -> Result<u64, AsmError> {
    let (lo, hi) = if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) };
    if v < lo || v > hi {
        return Err(AsmError::OutOfRange);
    }
    Ok((v as u64) & (u64::MAX >> (64 - bits)))
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_words() {
        assert_eq!(words("lw {rd}, {imm}({rs1})"), ["lw", "{rd}", ",", "{imm}", "(", "{rs1}", ")"]);
        assert_eq!(words("nop"), ["nop"]);
    }
}
