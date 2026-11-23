//! OneSpec-A (OSA): a small C-like language, and its compiler to any ISA
//! whose spec describes how. `no_std` with no dependencies beyond
//! OneSpec's own, so it runs anywhere, the browser included.

#![no_std]

extern crate alloc;

pub mod ast;
pub mod codegen;
pub mod driver;
pub mod interp;
pub mod ir;
pub mod lower;
pub mod opt;
pub mod parse;
pub mod target;
pub mod verify;

use alloc::collections::BTreeMap;
use alloc::string::String;

/// Parses and lowers `src` for words of `word_bits` bits; `symbols` are
/// constants the program may name.
pub fn compile(src: &str, symbols: &BTreeMap<String, u64>, word_bits: u32) -> Result<ir::Program, onespec_expr::Error> {
    lower::lower(&parse::parse(src)?, symbols, word_bits)
}

/// OSA's arithmetic library: `mul`, `divu`, `modu`, and `divmod`.
pub const ARITH: &str = include_str!("../arith.osa");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interp::{Machine, Memory};
    use alloc::format;
    use alloc::string::ToString;
    use alloc::vec::Vec;

    /// Memory that records every byte written to `OUT` (0x100).
    #[derive(Default)]
    struct Console {
        memory: BTreeMap<u64, u8>,
        out: Vec<u8>,
    }

    impl Memory for Console {
        fn read(&mut self, addr: u64) -> u8 {
            self.memory.read(addr)
        }
        fn write(&mut self, addr: u64, value: u8) {
            if addr == 0x100 { self.out.push(value) } else { self.memory.write(addr, value) }
        }
    }

    /// Runs `main` of `src` with the arithmetic library, on words of
    /// `word_bits` bits; returns its result and what it printed.
    fn run(src: &str, word_bits: u32) -> (u64, String) {
        let symbols = BTreeMap::from([("OUT".to_string(), 0x100)]);
        let program = compile(&format!("{ARITH}\n{src}"), &symbols, word_bits).unwrap();
        let machine = Machine { word_bits, big_endian: true, stack_top: 0x8000, max_steps: 1_000_000 };
        let mut console = Console::default();
        let result = machine.run_program(&program, 0x100, &mut console).unwrap();
        (result, String::from_utf8(console.out).unwrap())
    }

    #[test]
    fn arithmetic_library() {
        for (bits, max) in [(16, 0xFFFF), (32, 0xFFFF_FFFF)] {
            let r = |expr: &str| run(&format!("fn main() {{ return {expr}; }}"), bits).0;
            assert_eq!([r("mul(123, 45)"), r("divu(5535, 45)"), r("modu(5535, 45)")], [5535, 123, 0]);
            assert_eq!([r("mul(-1, -1)"), r("divu(-1, 1)"), r("divu(7, 0)"), r("modu(7, 0)")], [1, max, max, 7]);
        }
    }

    #[test]
    fn prints_in_decimal() {
        let src = "
            fn print(n) {
                if n >=u 10 {
                    print(divu(n, 10));
                }
                var console: *u8 = OUT;
                *console = '0' + modu(n, 10);
            }

            fn main() {
                var a = 0;
                var b = 1;
                var i = 0;
                while i <u 12 {
                    print(a);
                    var out: *u8 = OUT;
                    *out = ' ';
                    var t = a + b;
                    a = b;
                    b = t;
                    i = i + 1;
                }
                return a;
            }";
        assert_eq!(run(src, 16), (144, "0 1 1 2 3 5 8 13 21 34 55 89 ".to_string()));
    }
}
