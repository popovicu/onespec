//! Syntax highlighting data: how to split the ISA's assembly into colored
//! pieces, as JSON that editors and web pages can use.

use super::rust_asm::words;
use crate::spec::Isa;
use serde::Serialize;

/// The directives the generated assembler reads.
const DIRECTIVES: [&str; 4] = [".ascii", ".byte", ".word", ".zero"];

/// Ends a word: no more of the characters the assembler takes as part of it.
const END: &str = "(?![A-Za-z0-9_.])";

#[derive(Serialize)]
struct Highlight<'a> {
    name: &'a str,
    tokens: Vec<Token>,
}

#[derive(Serialize)]
struct Token {
    kind: &'static str,
    regex: String,
}

pub fn emit(isa: &Isa) -> Result<String, String> {
    let mut mnemonics: Vec<String> = Vec::new();
    for i in &isa.insns {
        let format = isa.format(&i.format).ok_or_else(|| format!("no format {:?}", i.format))?;
        // Every word a template spells out, the mnemonic first.
        for word in words(&i.asm_template(format)) {
            if word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && !mnemonics.contains(&word) {
                mnemonics.push(word);
            }
        }
    }
    let registers = isa.regfiles.iter().flat_map(|r| {
        let plain = (0..r.count).map(|i| format!("{}{i}", r.name));
        r.aliases.iter().cloned().chain(plain)
    });
    // In order: at each position, the first that matches wins.
    let tokens = [
        ("comment", "#.*".into()),
        ("string", r#""(?:[^"\\\n]|\\.)*"?"#.into()),
        ("directive", any(DIRECTIVES.map(String::from))),
        ("label", r"[A-Za-z_][A-Za-z0-9_]*(?=[ \t]*:)".into()),
        ("mnemonic", any(mnemonics)),
        ("register", any(registers)),
        ("number", format!("(?:0x[0-9A-Fa-f]+|0b[01]+|[0-9]+){END}")),
        ("invalid", "[0-9.][A-Za-z0-9_.]*".into()),
        ("name", "[A-Za-z_][A-Za-z0-9_]*".into()),
    ];
    let tokens = tokens.into_iter().filter(|(_, regex)| !regex.is_empty());
    let highlight = Highlight { name: &isa.name, tokens: tokens.map(|(kind, regex)| Token { kind, regex }).collect() };
    Ok(serde_json::to_string_pretty(&highlight).expect("highlighting always serializes") + "\n")
}

/// Any of these whole words, or nothing if there are none.
fn any(words: impl IntoIterator<Item = String>) -> String {
    let words: Vec<String> = words.into_iter().map(|w| w.replace('.', r"\.")).collect();
    if words.is_empty() { String::new() } else { format!("(?:{}){END}", words.join("|")) }
}

#[cfg(test)]
mod tests {
    use crate::emit::rust_asm;
    use crate::testing::tiny;

    /// The directives here are the ones the generated assembler matches on.
    #[test]
    fn directives_are_the_assemblers() {
        let asm = rust_asm::emit(&tiny()).unwrap();
        let data = asm.split("\nfn data(").nth(1).unwrap().split("\n}\n").next().unwrap();
        let arms = data.lines().filter_map(|l| l.strip_prefix("        \"")?.split_once("\" =>"));
        let mut read: Vec<&str> = arms.map(|(directive, _)| directive).collect();
        read.sort();
        assert_eq!(read, super::DIRECTIVES);
    }

    #[test]
    fn leaves_out_what_an_isa_lacks() {
        let mut isa = tiny();
        isa.regfiles.clear();
        assert!(!super::emit(&isa).unwrap().contains("register"));
    }
}
