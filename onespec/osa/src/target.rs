//! What an ISA supplies so that OSA can compile for it: six registers
//! with roles, and a recipe for each operation, as assembly.
//!
//! Registers: `sp`, the stack pointer; `link`, where `call` leaves the
//! return address; `a` and `b`, the operands; `t` and `u`, temporaries.
//!
//! A recipe is assembly in which `{a}`, `{b}`, `{t}`, and `{u}` stand for
//! those registers, `{k}` for a constant (a word, as an unsigned number),
//! and `{label}` for a label. A recipe does what its meaning says, and may
//! change `t` and `u`; every other register except its result keeps its
//! value. `push`, `pop`, `load_frame`, and `store_frame` must work with
//! `a`, `b`, and `link` as `{a}`; `const`, `frame`, and loads with `a`
//! and `b`.
//!
//! Some recipes are optional, there to make code smaller: `load_frame` and
//! `store_frame` reach a word in the frame directly, and `add_k` and the
//! like apply an operation to a constant.
//!
//! The recipes that take a constant may also have narrow versions, for
//! constants that fit in fewer bits, signed, which they take as signed
//! numbers: `frame_s6` is `frame` for `k` in -32..32. So may those that
//! take a label, for a label that many instructions away from each of
//! theirs: `jump_s9` reaches from 256 back to 255 ahead. Code generation
//! picks the narrowest that takes its constant or label.
//!
//! An ISA that takes interrupts may have the four `interrupt` recipes, for
//! programs with an `interrupt fn`. The program then starts with
//! `interrupt_start`, which jumps to `{label}`, and whatever follows it
//! must be where the ISA takes interrupts: the entry, which is
//! `interrupt_enter`, a call of the interrupt function, and
//! `interrupt_exit`. An interrupt may come between any two instructions,
//! even within a recipe, so `interrupt_enter` saves `a`, `b`, `t`, `u`, and
//! `link` below `sp`, and `interrupt_exit` restores them and returns to
//! the interrupted instruction; and no recipe may keep anything below `sp`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A target, as its ISA crate's `osa` module describes it.
pub struct Target<'a> {
    pub word_bits: u32,
    pub big_endian: bool,
    /// Each role and its register.
    pub registers: &'a [(&'a str, &'a str)],
    pub recipes: &'a [(&'a str, &'a str)],
}

impl Target<'_> {
    pub fn recipe(&self, name: &str) -> Option<&str> {
        self.recipes.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
    }

    /// The register playing `role`.
    pub fn register(&self, role: &str) -> &str {
        self.registers.iter().find(|(r, _)| *r == role).map_or("", |(_, n)| *n)
    }

    /// `recipe` with its placeholders filled in, as lines; `{a}` may be
    /// played by another role.
    pub fn fill(&self, recipe: &str, a: &str, k: impl core::fmt::Display, label: &str) -> String {
        let mut text = recipe.replace("{a}", self.register(a)).replace("{k}", &k.to_string()).replace("{label}", label);
        for role in ["b", "t", "u"] {
            text = text.replace(&format!("{{{role}}}"), self.register(role));
        }
        text + "\n"
    }
}

pub struct Recipe {
    pub name: &'static str,
    /// What it does, in the semantics language; `W` is the word width.
    pub meaning: &'static str,
    /// The placeholders it may use besides `{t}` and `{u}`.
    pub uses: &'static [&'static str],
    pub optional: bool,
}

const fn r(name: &'static str, meaning: &'static str, uses: &'static [&'static str]) -> Recipe {
    Recipe { name, meaning, uses, optional: false }
}

const fn o(name: &'static str, meaning: &'static str) -> Recipe {
    Recipe { name, meaning, uses: &["a", "k"], optional: true }
}

const AB: &[&str] = &["a", "b"];

/// Every recipe. Loads and stores of the word's width and of bytes are
/// required; other widths are optional, and pointers to them work only
/// where they exist.
pub const RECIPES: &[Recipe] = &[
    r("const", "a <- k", &["a", "k"]),
    r("frame", "a <- sp + k", &["a", "k"]),
    o("load_frame", "a <- memW[sp + k]"),
    o("store_frame", "memW[sp + k] <- a"),
    r("adjust_sp", "sp <- sp + k", &["k"]),
    r("move", "b <- a", AB),
    r("push", "sp <- sp - W/8; memW[sp - W/8] <- a", &["a"]),
    r("pop", "a <- memW[sp]; sp <- sp + W/8", &["a"]),
    r("load8", "a <- mem8[a]", &["a"]),
    r("load16", "a <- mem16[a]", &["a"]),
    r("load32", "a <- mem32[a]", &["a"]),
    r("load64", "a <- mem64[a]", &["a"]),
    r("store8", "mem8[a] <- b", AB),
    r("store16", "mem16[a] <- b", AB),
    r("store32", "mem32[a] <- b", AB),
    r("store64", "mem64[a] <- b", AB),
    r("add", "a <- a + b", AB),
    r("sub", "a <- a - b", AB),
    r("and", "a <- a & b", AB),
    r("or", "a <- a | b", AB),
    r("xor", "a <- a ^ b", AB),
    r("shl", "a <- a << b", AB),
    r("shru", "a <- a >>u b", AB),
    r("shrs", "a <- a >>s b", AB),
    o("add_k", "a <- a + k"),
    o("and_k", "a <- a & k"),
    o("shl_k", "a <- a << k, for k < W"),
    o("shru_k", "a <- a >>u k, for k < W"),
    o("shrs_k", "a <- a >>s k, for k < W"),
    r("eq", "a <- (a == b) ? 1 : 0", AB),
    r("lts", "a <- (a <s b) ? 1 : 0", AB),
    r("ltu", "a <- (a <u b) ? 1 : 0", AB),
    r("jump", "pc <- label", &["label"]),
    r("branch_zero", "if a == 0 { pc <- label }", &["a", "label"]),
    r("call", "link <- the next instruction; pc <- label", &["label"]),
    // How a program stops: the label is the halt instruction's own.
    r("halt", "pc <- label, which is pc", &["label"]),
    r("return", "pc <- link", &[]),
    // Taking interrupts; see above.
    Recipe { name: "interrupt_start", meaning: "pc <- label", uses: &["label"], optional: true },
    Recipe { name: "interrupt_enter", meaning: "saves a, b, t, u, and link below sp", uses: AB, optional: true },
    Recipe {
        name: "interrupt_exit",
        meaning: "restores what interrupt_enter saved, and returns from the interrupt",
        uses: AB,
        optional: true,
    },
    Recipe { name: "interrupts_on", meaning: "turns interrupts on", uses: &[], optional: true },
];

/// The recipes an `interrupt fn` needs.
pub const INTERRUPT_RECIPES: &[&str] = &["interrupt_start", "interrupt_enter", "interrupt_exit", "interrupts_on"];

/// The recipe `name` is a narrow version of, and the signed bits its
/// constants fit in; or `name` itself.
pub fn narrow(name: &str) -> (&str, Option<u32>) {
    let takes_k = |base| RECIPES.iter().any(|r| r.name == base && (r.uses.contains(&"k") || r.uses.contains(&"label")));
    match name.rsplit_once("_s").map(|(base, bits)| (base, bits.parse())) {
        Some((base, Ok(bits))) if takes_k(base) => (base, Some(bits)),
        _ => (name, None),
    }
}

/// The instructions in assembly: lines other than labels and comments.
pub fn instructions(text: &str) -> usize {
    let code = |l: &&str| !l.is_empty() && !l.starts_with('#') && !l.ends_with(':');
    text.lines().map(str::trim).filter(code).count()
}

/// Whether a target must have the recipe `name`, for words of `word_bits`.
pub fn required(name: &str, word_bits: u32) -> bool {
    match name.strip_prefix("load").or(name.strip_prefix("store")).map(str::parse::<u32>) {
        Some(Ok(bits)) => bits == 8 || bits == word_bits,
        _ => RECIPES.iter().any(|r| r.name == name && !r.optional),
    }
}

/// The placeholders in `text`: the names between `{` and `}`.
pub fn placeholders(text: &str) -> Vec<&str> {
    text.split('{').skip(1).filter_map(|s| s.split_once('}').map(|(name, _)| name)).collect()
}

/// Problems with `recipes`, as (name, text) pairs, for words of
/// `word_bits`: unknown or missing recipes, widths beyond the word, and
/// placeholders a recipe may not use.
pub fn check<'a>(recipes: impl Iterator<Item = (&'a str, &'a str)> + Clone, word_bits: u32) -> Vec<String> {
    let mut errors = Vec::new();
    for (name, text) in recipes.clone() {
        let (base, narrow) = narrow(name);
        let Some(r) = RECIPES.iter().find(|r| r.name == base) else {
            errors.push(format!("unknown recipe {name}"));
            continue;
        };
        if narrow.is_some_and(|bits| bits < 2 || bits > word_bits) {
            errors.push(format!("recipe {name} takes 2 to {word_bits} bits"));
        }
        let bits = name.trim_start_matches(|c: char| c.is_ascii_alphabetic()).parse().unwrap_or(0);
        if bits > word_bits {
            errors.push(format!("recipe {name} is wider than a {word_bits}-bit word"));
        }
        for p in placeholders(text) {
            if !r.uses.contains(&p) && p != "t" && p != "u" {
                errors.push(format!("recipe {name} uses {{{p}}}, which it does not have"));
            }
        }
    }
    for r in RECIPES.iter().filter(|r| required(r.name, word_bits)) {
        if !recipes.clone().any(|(name, _)| name == r.name) {
            errors.push(format!("recipe {} is missing: {}", r.name, r.meaning));
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recipe for every operation a 16-bit target needs, each trivially.
    fn complete() -> Vec<(&'static str, &'static str)> {
        RECIPES.iter().filter(|r| required(r.name, 16)).map(|r| (r.name, "nop")).collect()
    }

    #[test]
    fn required_recipes() {
        assert!(required("add", 16) && required("load8", 16) && required("store16", 16));
        assert!(!required("load32", 16) && !required("store64", 32) && !required("load_frame", 16));
        assert_eq!(check(complete().into_iter(), 16), Vec::<String>::new());
        let missing = complete().into_iter().filter(|(n, _)| *n != "eq");
        assert_eq!(check(missing, 16), ["recipe eq is missing: a <- (a == b) ? 1 : 0"]);
    }

    #[test]
    fn placeholders_and_widths() {
        assert_eq!(placeholders("ldi {a}, {k} & 0xff\nadd {t}, {u}"), ["a", "k", "t", "u"]);
        let mut recipes = complete();
        recipes.extend([("add", "add {a}, {a}, {b}"), ("jump", "jal zero, {a}"), ("load32", "lw {a}"), ("mul", "")]);
        recipes.extend([("frame_s6", "addi {a}, sp, {k}"), ("frame_s17", ""), ("add_s6", "")]);
        assert_eq!(
            check(recipes.into_iter(), 16),
            [
                "recipe jump uses {a}, which it does not have",
                "recipe load32 is wider than a 16-bit word",
                "unknown recipe mul",
                "recipe frame_s17 takes 2 to 16 bits",
                "unknown recipe add_s6",
            ]
        );
    }
}
