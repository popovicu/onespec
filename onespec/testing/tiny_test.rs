//! Hand-checked facts about the generated `tiny` crate.

// Binary literals are grouped by field: op, rd, rs.
#![allow(clippy::unusual_byte_groupings)]

use tiny::Insn;

#[test]
fn encodes_known_bits() {
    assert_eq!(Insn::Add { rd: 1, rs: 2 }.encode(), 0b0001_01_10);
    assert_eq!(Insn::Mov { rd: 3, rs: 0 }.encode(), 0b0000_11_00);
}

#[test]
fn decodes_known_bits() {
    assert_eq!(Insn::decode(0b0000_11_01), Some(Insn::Mov { rd: 3, rs: 1 }));
    assert_eq!(Insn::decode(0b0001_00_10), Some(Insn::Add { rd: 0, rs: 2 }));
    assert_eq!(Insn::decode(0b1111_00_00), None);
}

#[test]
fn names() {
    assert_eq!(Insn::Add { rd: 0, rs: 0 }.name(), "add");
}

#[test]
fn machine_starts_zeroed() {
    let m = tiny::Machine::new();
    assert_eq!((m.pc, m.r), (0, [0; 4]));
}

/// The whole 8-bit address space.
struct Ram([u8; 256]);

impl tiny::Bus for Ram {
    fn read(&mut self, addr: u8) -> u8 {
        self.0[addr as usize]
    }
    fn write(&mut self, addr: u8, value: u8) {
        self.0[addr as usize] = value;
    }
}

#[test]
fn execute_mov_and_wrapping_add() {
    let mut ram = Ram([0; 256]);
    let mut m = tiny::Machine::new();
    m.r = [0xFFFF, 2, 5, 0];
    m.execute(Insn::Mov { rd: 3, rs: 2 }, &mut ram);
    m.execute(Insn::Add { rd: 0, rs: 1 }, &mut ram);
    assert_eq!((m.r, m.pc), ([1, 2, 5, 5], 2));
}

#[test]
fn step_fetches_decodes_and_faults() {
    let mut ram = Ram([0; 256]);
    ram.0[..2].copy_from_slice(&[0b0001_01_10, 0b1111_0000]);
    let mut m = tiny::Machine::new();
    m.r[2] = 7;
    assert_eq!(m.step(&mut ram), Ok(Insn::Add { rd: 1, rs: 2 }));
    assert_eq!(m.r[1], 7);
    assert_eq!(m.step(&mut ram), Err(tiny::Fault::Illegal { pc: 1, bits: 0b1111_0000 }));
}

#[test]
fn loads_are_little_endian_and_addresses_wrap() {
    let mut ram = Ram([0; 256]);
    ram.0[10] = 0x34;
    ram.0[11] = 0x12;
    ram.0[255] = 0xCD;
    ram.0[0] = 0xAB;
    let mut m = tiny::Machine::new();
    m.r = [0, 0, 10, 0x01FF]; // the address is the low 8 bits: 0xff
    m.execute(Insn::Ld { rd: 0, rs: 2 }, &mut ram);
    m.execute(Insn::Ld { rd: 1, rs: 3 }, &mut ram);
    assert_eq!(m.r[..2], [0x1234, 0xABCD]);
}

#[test]
fn programs_fit_in_the_address_space() {
    use tiny::asm::{AsmError, assemble};
    let full = "mov r0, r1\n".repeat(256);
    assert_eq!(assemble(&full).map(|b| b.len()), Ok(256));
    assert_eq!(assemble(&format!("{full}end:\n")).map(|b| b.len()), Ok(256), "a label alone takes no space");
    assert_eq!(assemble(&format!("{full}mov r0, r1")), Err((257, AsmError::TooLong)));
}
