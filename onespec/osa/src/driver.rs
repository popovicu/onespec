//! What a command-line compiler does, without the command line: sources
//! in; assembly, or the interpreter's answer, out.

use crate::ast::{BinOp, UnOp};
use crate::interp::Machine;
use crate::target::Target;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use onespec_expr::Error;
use onespec_expr::parse::{Grammar, Parser, parse_expr};

/// A source file: its name, for errors, and its text.
pub struct Source<'a> {
    pub name: &'a str,
    pub text: &'a str,
}

/// Evaluates an expression of numbers and `symbols` as it parses it.
struct Value<'a>(&'a BTreeMap<String, u64>);

impl Grammar for Value<'_> {
    type Expr = u64;

    fn operand(&self, p: &mut Parser) -> Result<u64, Error> {
        if let Some((n, _)) = p.int() {
            return Ok(n);
        }
        let pos = p.pos();
        let (name, _) = p.ident().map_err(|_| p.unexpected("a number or a symbol"))?;
        self.0.get(&name).copied().ok_or(Error::at(pos, format!("unknown symbol {name}")))
    }

    fn unary(&self, op: UnOp, x: u64) -> u64 {
        match op {
            UnOp::Neg => x.wrapping_neg(),
            UnOp::Not => !x,
        }
    }

    fn binary(&self, op: BinOp, a: u64, b: u64) -> u64 {
        match op {
            BinOp::Add => a.wrapping_add(b),
            BinOp::Sub => a.wrapping_sub(b),
            BinOp::And => a & b,
            BinOp::Or => a | b,
            BinOp::Xor => a ^ b,
            BinOp::Shl => a.checked_shl(b as u32).unwrap_or(0),
            BinOp::ShrU => a.checked_shr(b as u32).unwrap_or(0),
            BinOp::ShrS => ((a as i64) >> b.min(63)) as u64,
            BinOp::Eq => (a == b) as u64,
            BinOp::Ne => (a != b) as u64,
            BinOp::LtS => ((a as i64) < (b as i64)) as u64,
            BinOp::LtU => (a < b) as u64,
            BinOp::LeS => ((a as i64) <= (b as i64)) as u64,
            BinOp::LeU => (a <= b) as u64,
            BinOp::GtS => ((a as i64) > (b as i64)) as u64,
            BinOp::GtU => (a > b) as u64,
            BinOp::GeS => ((a as i64) >= (b as i64)) as u64,
            BinOp::GeU => (a >= b) as u64,
        }
    }

    fn cond(&self, c: u64, a: u64, b: u64) -> u64 {
        if c != 0 { a } else { b }
    }
}

/// The value of `expr`, e.g. `RAM + RAM_SIZE`, given `symbols`.
pub fn value(expr: &str, symbols: &BTreeMap<String, u64>) -> Result<u64, String> {
    parse_expr(expr, &[], &Value(symbols)).map_err(|e| format!("{expr}: {}", e.msg))
}

/// Reads a symbols file, as `onespec_system` writes it: `NAME = value`
/// lines, where a value may use the names before it; `#` starts a comment.
pub fn symbols(text: &str) -> Result<BTreeMap<String, u64>, String> {
    let mut out = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (name, expr) = line.split_once('=').ok_or(format!("symbols line {}: expected NAME = value", n + 1))?;
        let v = value(expr.trim(), &out).map_err(|e| format!("symbols line {}: {e}", n + 1))?;
        out.insert(name.trim().into(), v);
    }
    Ok(out)
}

/// The sources as one program, and where each starts in it.
fn join(sources: &[Source]) -> (String, Vec<usize>) {
    let (mut all, mut starts) = (String::new(), Vec::new());
    for s in sources {
        starts.push(all.len());
        all += s.text;
        all += "\n";
    }
    (all, starts)
}

/// `file:line:column: message` for an error at `pos` in the joined sources.
fn locate(sources: &[Source], starts: &[usize], e: &Error) -> String {
    let i = starts.iter().rposition(|&s| s <= e.pos).unwrap_or(0);
    let before = &sources[i].text[..(e.pos - starts[i]).min(sources[i].text.len())];
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |p| p + 1) + 1;
    format!("{}:{line}:{column}: {}", sources[i].name, e.msg)
}

fn lower(sources: &[Source], symbols: &BTreeMap<String, u64>, word_bits: u32) -> Result<crate::ir::Program, String> {
    let (all, starts) = join(sources);
    crate::compile(&all, symbols, word_bits).map_err(|e| locate(sources, &starts, &e))
}

/// Assembly for `sources`, whose stack starts at `stack_top`.
pub fn compile(
    sources: &[Source],
    symbols: &BTreeMap<String, u64>,
    t: &Target,
    stack_top: u64,
) -> Result<String, String> {
    crate::codegen::emit(&lower(sources, symbols, t.word_bits)?, t, stack_top)
}

/// What `main` returns, as the interpreter runs it, with globals where the
/// compiled program has them: after the code, as `size` says, which gives
/// the bytes the assembly assembles to.
pub fn interpret(
    sources: &[Source],
    symbols: &BTreeMap<String, u64>,
    t: &Target,
    stack_top: u64,
    size: &dyn Fn(&str) -> Result<u64, String>,
) -> Result<u64, String> {
    let program = lower(sources, symbols, t.word_bits)?;
    let data = size(&crate::codegen::emit(&program, t, stack_top)?)? - crate::codegen::data_bytes(&program, t);
    let machine = Machine { word_bits: t.word_bits, big_endian: t.big_endian, stack_top, max_steps: 10_000_000 };
    machine.run_program(&program, data, &mut BTreeMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn symbols_and_values() {
        let s = symbols("# a board\nRAM = 0x0\nRAM_SIZE = 0xff00\n\nTOP = RAM + RAM_SIZE\n").unwrap();
        assert_eq!((s["RAM_SIZE"], s["TOP"]), (0xff00, 0xff00));
        assert_eq!(value("RAM_SIZE >>u 8 | 1", &s), Ok(0xff));
        assert_eq!(value("ROM + 1", &s), Err("ROM + 1: unknown symbol ROM".to_string()));
        assert_eq!(symbols("A 1"), Err("symbols line 1: expected NAME = value".to_string()));
    }

    #[test]
    fn errors_name_the_file_and_line() {
        let sources = [
            Source { name: "lib.osa", text: "fn f() {}\n" },
            Source { name: "main.osa", text: "fn main() {\n  return x;\n}" },
        ];
        let t = crate::codegen::tests::target();
        assert_eq!(compile(&sources, &BTreeMap::new(), &t, 0), Err("main.osa:2:10: unknown name x".to_string()));
        let sources = [Source { name: "main.osa", text: "fn main() { return 6 + 7; }" }];
        assert_eq!(interpret(&sources, &BTreeMap::new(), &t, 0, &|_| Ok(0x40)), Ok(13));
    }

    #[test]
    fn globals_lie_after_the_code() {
        // Two words of data end the 0x40 bytes the program assembles to.
        let sources = [Source { name: "main.osa", text: "var a; var b; fn main() { return &b; }" }];
        let t = crate::codegen::tests::target();
        assert_eq!(interpret(&sources, &BTreeMap::new(), &t, 0, &|_| Ok(0x40)), Ok(0x3E));
    }
}
