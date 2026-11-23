//! Hand-checked behaviour of the generated Iota crate: one test per group
//! of instructions, with expected values worked out by hand.

use iota::{Insn, Machine};

/// The whole 16-bit address space.
struct Ram(Vec<u8>);

impl iota::Bus for Ram {
    fn read(&mut self, addr: u16) -> u8 {
        self.0[addr as usize]
    }
    fn write(&mut self, addr: u16, value: u8) {
        self.0[addr as usize] = value;
    }
}

/// Runs `insns` one after another on a machine with registers `x`.
fn run(x: [u16; 8], insns: &[Insn]) -> (Machine, Ram) {
    let (mut m, mut ram) = (Machine::new(), Ram(vec![0; 1 << 16]));
    for (i, v) in x.into_iter().enumerate() {
        m.set_x(i, v);
    }
    for &insn in insns {
        m.execute(insn, &mut ram);
    }
    (m, ram)
}

#[test]
fn x0_is_always_zero() {
    let (m, _) = run([0; 8], &[Insn::Addi { rd: 0, rs1: 0, imm: 5 }, Insn::Addi { rd: 3, rs1: 0, imm: 1 }]);
    assert_eq!((m.x[0], m.x[3]), (0, 1));
}

#[test]
fn alu() {
    let x = [0, 0x8000, 3, 0, 0, 0, 0, 0];
    let ops = [
        (Insn::Add { rd: 3, rs1: 1, rs2: 2 }, 0x8003),
        (Insn::Sub { rd: 3, rs1: 2, rs2: 1 }, 0x8003),
        (Insn::And { rd: 3, rs1: 1, rs2: 1 }, 0x8000),
        (Insn::Or { rd: 3, rs1: 1, rs2: 2 }, 0x8003),
        (Insn::Xor { rd: 3, rs1: 2, rs2: 2 }, 0),
        (Insn::Sll { rd: 3, rs1: 2, rs2: 2 }, 24),
        (Insn::Srl { rd: 3, rs1: 1, rs2: 2 }, 0x1000),
        (Insn::Sra { rd: 3, rs1: 1, rs2: 2 }, 0xF000),
    ];
    for (insn, want) in ops {
        assert_eq!(run(x, &[insn]).0.x[3], want, "{insn:?}");
    }
}

#[test]
fn shift_amount_uses_the_low_four_bits() {
    let x = [0, 1, 17, 0, 0, 0, 0, 0];
    assert_eq!(run(x, &[Insn::Sll { rd: 3, rs1: 1, rs2: 2 }]).0.x[3], 2);
}

#[test]
fn compares() {
    let x = [0, 0xFFFF, 1, 0, 0, 0, 0, 0];
    assert_eq!(run(x, &[Insn::Slt { rd: 3, rs1: 1, rs2: 2 }]).0.x[3], 1, "-1 < 1");
    assert_eq!(run(x, &[Insn::Sltu { rd: 3, rs1: 1, rs2: 2 }]).0.x[3], 0, "0xffff > 1");
}

#[test]
fn immediates_are_signed() {
    let x = [0, 10, 0, 0, 0, 0, 0, 0];
    assert_eq!(run(x, &[Insn::Addi { rd: 3, rs1: 1, imm: 0x3F }]).0.x[3], 9, "imm = -1");
    assert_eq!(run(x, &[Insn::Andi { rd: 3, rs1: 1, imm: 0x3E }]).0.x[3], 10, "imm = -2");
}

#[test]
fn any_constant_in_two_instructions() {
    let (m, _) = run([0; 8], &[Insn::Ldi { r: 3, imm: 0xCD }, Insn::Ldh { r: 3, imm: 0xAB }]);
    assert_eq!(m.x[3], 0xABCD);
    let (m, _) = run([0; 8], &[Insn::Ldi { r: 3, imm: 0x100 }]);
    assert_eq!(m.x[3], 0xFF00, "ldi -256");
}

#[test]
fn memory_is_little_endian_words() {
    let x = [0, 0x100, 0xBEEF, 0, 0, 0, 0, 0];
    let (m, ram) = run(x, &[Insn::Sw { rs2: 2, rs1: 1, imm: 0x3E }, Insn::Lw { rd: 3, rs1: 1, imm: 0x3E }]);
    assert_eq!(ram.0[0xFE..0x100], [0xEF, 0xBE], "stored at 0x100 - 2");
    assert_eq!(m.x[3], 0xBEEF);
}

#[test]
fn branches_count_instructions_from_the_branch() {
    let mut x = [0; 8];
    x[1] = 1;
    let (mut m, mut ram) = run(x, &[]);
    m.pc = 100;
    m.execute(Insn::Bz { rs1: 0, off: 0x1FD }, &mut ram); // off = -3
    assert_eq!(m.pc, 94);
    m.execute(Insn::Bnz { rs1: 0, off: 0x1FD }, &mut ram);
    assert_eq!(m.pc, 96);
    m.execute(Insn::Bnz { rs1: 1, off: 5 }, &mut ram);
    assert_eq!(m.pc, 106);
}

#[test]
fn jumps_link_the_next_instruction() {
    let (mut m, mut ram) = run([0; 8], &[]);
    m.pc = 10;
    m.execute(Insn::Jal { rd: 1, off: 5 }, &mut ram);
    assert_eq!((m.pc, m.x[1]), (20, 12));
    m.execute(Insn::Jalr { rd: 1, rs1: 1, imm: 0 }, &mut ram);
    assert_eq!((m.pc, m.x[1]), (12, 22), "jalr reads ra before overwriting it");
}

#[test]
fn encodings() {
    assert_eq!(Insn::Add { rd: 1, rs1: 2, rs2: 3 }.encode(), 0x0298);
    assert_eq!(Insn::Sub { rd: 1, rs1: 2, rs2: 3 }.encode(), 0x0299);
    assert_eq!(Insn::Ldh { r: 3, imm: 0xAB }.encode(), 0x76AB);
    assert_eq!(Insn::decode(0xE000), None, "opcode 0xE is reserved");
}

#[test]
fn disassembly_uses_aliases_and_signed_immediates() {
    assert_eq!(Insn::Lw { rd: 3, rs1: 2, imm: 0x3E }.to_string(), "lw a0, -2(sp)");
    assert_eq!(Insn::Bnz { rs1: 6, off: 0x1FD }.to_string(), "bnz t0, -3");
    assert_eq!(Insn::Ldh { r: 0, imm: 0xAB }.to_string(), "ldh zero, 171");
}

#[test]
fn assembly_accepts_aliases_and_register_numbers() {
    use iota::asm::assemble_line;
    assert_eq!(assemble_line("lw a0, -2(sp)"), Ok(Insn::Lw { rd: 3, rs1: 2, imm: 0x3E }));
    assert_eq!(assemble_line("add x3, x2, zero"), Ok(Insn::Add { rd: 3, rs1: 2, rs2: 0 }));
    assert_eq!(assemble_line("ldi t0, -256"), Ok(Insn::Ldi { r: 6, imm: 0x100 }));
}
