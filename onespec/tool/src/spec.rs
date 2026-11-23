//! The spec as the tool sees it: a direct mirror of the JSON written by
//! `onespec/spec.bzl`. Unknown keys are rejected so the two sides cannot
//! silently drift apart.

pub use crate::system::{State, StateKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Isa {
    pub name: String,
    pub doc: String,
    pub insn_bits: u32,
    pub word_bits: u32,
    pub address_bits: u32,
    pub endian: Endian,
    pub regfiles: Vec<RegFile>,
    pub formats: Vec<Format>,
    pub insns: Vec<Insn>,
    /// Registers outside the register files, named in semantics.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub state: Vec<State>,
    /// How the ISA takes an interrupt, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interrupt: Option<Interrupt>,
    /// How OSA compiles for the ISA, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub osa: Option<OsaTarget>,
}

/// How an ISA takes an interrupt: when a device asks and `when` holds,
/// `then` runs before the next instruction.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Interrupt {
    pub when: String,
    pub then: String,
    /// Both parsed (see `sem::json`), written by `onespec check`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_tree: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then_tree: Option<serde_json::Value>,
}

/// What the ISA supplies for OSA: registers by role, and a recipe per
/// operation (see `onespec_osa::target`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OsaTarget {
    pub sp: String,
    pub link: String,
    pub a: String,
    pub b: String,
    pub t: String,
    pub u: String,
    pub recipes: std::collections::BTreeMap<String, String>,
}

impl OsaTarget {
    /// Each role and the register that plays it.
    pub fn roles(&self) -> [(&str, &str); 6] {
        [("sp", &self.sp), ("link", &self.link), ("a", &self.a), ("b", &self.b), ("t", &self.t), ("u", &self.u)]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Endian {
    Little,
    Big,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegFile {
    pub name: String,
    pub doc: String,
    pub count: u32,
    pub width: u32,
    pub aliases: Vec<String>,
    pub constants: Vec<Constant>,
}

/// A register that always reads `value` and ignores writes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Constant {
    pub index: u32,
    pub value: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Format {
    pub name: String,
    pub doc: String,
    /// Most significant field first.
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    pub width: u32,
    pub fixed: bool,
    pub regfile: Option<String>,
    pub signed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Insn {
    pub name: String,
    pub doc: String,
    pub format: String,
    /// Value of every fixed field of the format.
    pub encoding: BTreeMap<String, u64>,
    pub semantics: String,
    /// The parsed semantics (see `sem::json`), written by `onespec check`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantics_tree: Option<serde_json::Value>,
    /// The assembly template, if not the default; see `asm_template`.
    pub custom_asm: Option<String>,
}

impl Isa {
    pub fn from_json(text: &str) -> Result<Isa, String> {
        serde_json::from_str(text).map_err(|e| format!("malformed spec: {e}"))
    }

    /// The register called `name`, by its alias or as `x3`: its file and
    /// index.
    pub fn register(&self, name: &str) -> Option<(&RegFile, u32)> {
        self.regfiles.iter().find_map(|r| {
            let alias = r.aliases.iter().position(|a| a == name).map(|i| i as u32);
            let plain = name.strip_prefix(r.name.as_str()).and_then(|i| i.parse().ok()).filter(|&i| i < r.count);
            alias.or(plain).map(|i| (r, i))
        })
    }

    pub fn format(&self, name: &str) -> Option<&Format> {
        self.formats.iter().find(|f| f.name == name)
    }
}

impl Format {
    /// Each field with the bit position of its least significant bit.
    pub fn layout(&self) -> Vec<(&Field, u32)> {
        let mut lsb: u32 = self.fields.iter().map(|f| f.width).sum();
        self.fields
            .iter()
            .map(|f| {
                lsb -= f.width;
                (f, lsb)
            })
            .collect()
    }

    /// Fields that are operands, i.e. not fixed, in format order.
    pub fn operands(&self) -> impl Iterator<Item = &Field> {
        self.fields.iter().filter(|f| !f.fixed)
    }
}

/// A mask of the low `bits` bits.
pub fn mask(bits: u32) -> u64 {
    if bits >= 64 { u64::MAX } else { (1 << bits) - 1 }
}

impl Insn {
    /// The bits this instruction's encoding fixes, as (mask, value): a word
    /// `w` is this instruction iff `w & mask == value`.
    pub fn match_bits(&self, format: &Format) -> (u64, u64) {
        let (mut m, mut v) = (0, 0);
        for (f, lsb) in format.layout() {
            if let Some(&x) = self.encoding.get(&f.name) {
                m |= mask(f.width) << lsb;
                v |= (x & mask(f.width)) << lsb;
            }
        }
        (m, v)
    }

    /// The assembly template: the declared one, or by default the mnemonic
    /// followed by every operand in format order, e.g. "add {rd}, {rs1}".
    pub fn asm_template(&self, format: &Format) -> String {
        if let Some(asm) = &self.custom_asm {
            return asm.clone();
        }
        let operands: Vec<String> = format.operands().map(|f| format!("{{{}}}", f.name)).collect();
        if operands.is_empty() { self.name.clone() } else { format!("{} {}", self.name, operands.join(", ")) }
    }
}

/// The `{name}` placeholders of an assembly template, in order.
pub fn placeholders(template: &str) -> Result<Vec<&str>, String> {
    let mut names = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find(['{', '}']) {
        if rest.as_bytes()[open] == b'}' {
            return Err(format!("unmatched '}}' in {template:?}"));
        }
        let after = &rest[open + 1..];
        let close = after.find(['{', '}']).filter(|&i| after.as_bytes()[i] == b'}');
        let close = close.ok_or_else(|| format!("unmatched '{{' in {template:?}"))?;
        names.push(&after[..close]);
        rest = &after[close + 1..];
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{tiny, wide};

    #[test]
    fn loads_tiny() {
        let isa = tiny();
        assert_eq!(isa.name, "tiny");
        assert_eq!(isa.insns.len(), 5);
        assert_eq!(isa.formats[0].fields[1].regfile.as_deref(), Some("r"));
    }

    #[test]
    fn loads_wide() {
        let isa = wide();
        assert_eq!(isa.endian, Endian::Big);
        assert_eq!(isa.regfiles[0].constants, vec![Constant { index: 15, value: 0xFFFF_FFFF }]);
        assert_eq!(isa.insns.iter().find(|i| i.name == "nop").unwrap().encoding["op"], 0xFFFF_FFFF);
    }

    #[test]
    fn default_asm_lists_operands_in_format_order() {
        let isa = wide();
        let asm = |i: usize| isa.insns[i].asm_template(isa.format(&isa.insns[i].format).unwrap());
        assert_eq!(asm(0), "add {rd}, {rs1}, {rs2}");
        assert_eq!(asm(3), "lbk {rd}, {off}({rs1}), {k}");
        assert_eq!(asm(7), "nop");
    }

    #[test]
    fn layout_counts_from_the_msb() {
        let isa = wide();
        let r = isa.format("R").unwrap();
        let lsbs: Vec<(&str, u32)> = r.layout().iter().map(|(f, l)| (f.name.as_str(), *l)).collect();
        assert_eq!(lsbs, [("op", 26), ("rd", 22), ("rs1", 18), ("rs2", 14), ("fn", 6), ("sub", 0)]);
    }

    #[test]
    fn match_bits_cover_fixed_fields() {
        let isa = wide();
        let (sltu, nop) = (&isa.insns[1], &isa.insns[7]);
        assert_eq!(sltu.match_bits(isa.format("R").unwrap()), (0xFC00_3FFF, 0x0000_0041));
        assert_eq!(nop.match_bits(isa.format("N").unwrap()), (0xFFFF_FFFF, 0xFFFF_FFFF));
    }

    #[test]
    fn placeholders_in_order() {
        assert_eq!(placeholders("lw {rd}, {imm}({rs1})"), Ok(vec!["rd", "imm", "rs1"]));
        assert_eq!(placeholders("nop"), Ok(vec![]));
        assert!(placeholders("lw {rd").unwrap_err().contains("unmatched '{'"));
        assert!(placeholders("lw rd}").unwrap_err().contains("unmatched '}'"));
        assert!(placeholders("lw {r{d}").unwrap_err().contains("unmatched '{'"));
    }

    #[test]
    fn rejects_unknown_keys() {
        let text = include_str!("../../testing/testdata/tiny.json").replace("\"doc\"", "\"docs\"");
        let err = Isa::from_json(&text).unwrap_err();
        assert!(err.contains("unknown field `docs`"), "{err}");
    }
}
