//! The board's playground, run natively: what the browser gets back.

use playground::{Mode, report};

#[test]
fn runs_osa_on_the_board() {
    let out = report(Mode::Osa, "fn main() { var c: *u8 = CONSOLE_DATA; *c = 'A'; return 42; }");
    assert!(out.starts_with("halted after "), "{out}");
    assert!(out.contains("console.DATA = \"A\""), "{out}");
    assert!(out.contains("x3 a0 = 0x2a (42)"), "{out}");
    // The interpreter knows nothing of the board's devices.
    assert!(!out.contains("interpreter"), "{out}");
}

#[test]
fn runs_assembly_with_the_board_symbols() {
    let out = report(
        Mode::Assembly,
        "ldi t0, CONSOLE_DATA & 0xFF\nldh t0, CONSOLE_DATA >> 8\nldi a0, 66\nsw a0, 0(t0)\ndone: jal zero, done",
    );
    assert!(out.contains("console.DATA = \"B\""), "{out}");
    // Five instructions, two bytes each; the symbols take no room.
    assert!(out.contains("program = 10 bytes\n"), "{out}");
}

#[test]
fn shows_every_byte_written() {
    let out = report(
        Mode::Assembly,
        "ldi t0, CONSOLE_DATA & 0xFF\nldh t0, CONSOLE_DATA >> 8\nldi a0, 0xAA\nsb a0, 0(t0)\nldi a0, 0x55\nsb a0, 0(t0)\ndone: jal zero, done",
    );
    assert!(out.contains(r#"console.DATA = "\xaaU""#), "{out}");
}

#[test]
fn shows_the_compiled_assembly_and_errors() {
    assert!(report(Mode::OsaAssembly, "fn main() {}").contains("osa_f_main:"));
    assert_eq!(report(Mode::Osa, "fn main() {\n  return x;\n}"), "program:2:10: unknown name x");
    assert_eq!(report(Mode::Assembly, "nop"), "line 1: UnknownInstruction");
}
