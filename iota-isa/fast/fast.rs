//! A hand-written Iota simulator, independent of the generated one: its own
//! registers, memory, and instruction semantics, written from the Iota
//! reference. Only decoding comes from the generated crate. Decoded
//! instructions are cached per address and dropped when memory under them
//! is written.
//!
//! It plugs into OneSpec through the `Sim` trait, and
//! `onespec_conformance_test` checks it against the generated reference.

use iota::{Fault, Insn, Machine, Sim};

pub struct Fast {
    pc: u16,
    x: [u16; 8],
    memory: Vec<u8>,
    decoded: Vec<Option<Insn>>,
    writes: Vec<(u16, u8)>,
}

impl Default for Fast {
    fn default() -> Self {
        Self::new()
    }
}

impl Fast {
    pub fn new() -> Fast {
        Fast { pc: 0, x: [0; 8], memory: vec![0; 1 << 16], decoded: vec![None; 1 << 16], writes: Vec::new() }
    }

    fn load16(&self, addr: u16) -> u16 {
        u16::from_le_bytes([self.memory[addr as usize], self.memory[addr.wrapping_add(1) as usize]])
    }

    fn store16(&mut self, addr: u16, value: u16) {
        let [lo, hi] = value.to_le_bytes();
        self.memory[addr as usize] = lo;
        self.memory[addr.wrapping_add(1) as usize] = hi;
        self.writes.extend([(addr, lo), (addr.wrapping_add(1), hi)]);
        // An instruction starting one byte earlier overlaps the stored word too.
        for a in [addr.wrapping_sub(1), addr, addr.wrapping_add(1)] {
            self.decoded[a as usize] = None;
        }
    }

    fn store8(&mut self, addr: u16, value: u8) {
        self.memory[addr as usize] = value;
        self.writes.push((addr, value));
        for a in [addr.wrapping_sub(1), addr] {
            self.decoded[a as usize] = None;
        }
    }

    fn decode(&mut self, pc: u16) -> Result<Insn, Fault> {
        if let Some(insn) = self.decoded[pc as usize] {
            return Ok(insn);
        }
        let bits = self.load16(pc);
        let insn = Insn::decode(bits).ok_or(Fault::Illegal { pc, bits })?;
        self.decoded[pc as usize] = Some(insn);
        Ok(insn)
    }
}

/// The low `bits` bits of `v`, sign-extended.
fn sext(v: u16, bits: u32) -> u16 {
    (((v << (16 - bits)) as i16) >> (16 - bits)) as u16
}

impl Sim for Fast {
    fn load(&mut self, program: &[u8]) {
        *self = Fast::new();
        self.memory[..program.len()].copy_from_slice(program);
    }

    fn set_state(&mut self, state: &Machine) {
        self.pc = state.pc;
        self.x = state.x;
    }

    fn step(&mut self) -> Result<(), Fault> {
        self.writes.clear();
        let pc = self.pc;
        let insn = self.decode(pc)?;
        let r = |i: u8| self.x[i as usize];
        let branch = |off: u16| pc.wrapping_add(sext(off, 9) << 1);
        let mut next = pc.wrapping_add(2);
        // The register written, if any, and its new value.
        let write = match insn {
            Insn::Add { rd, rs1, rs2 } => Some((rd, r(rs1).wrapping_add(r(rs2)))),
            Insn::Sub { rd, rs1, rs2 } => Some((rd, r(rs1).wrapping_sub(r(rs2)))),
            Insn::And { rd, rs1, rs2 } => Some((rd, r(rs1) & r(rs2))),
            Insn::Or { rd, rs1, rs2 } => Some((rd, r(rs1) | r(rs2))),
            Insn::Xor { rd, rs1, rs2 } => Some((rd, r(rs1) ^ r(rs2))),
            Insn::Sll { rd, rs1, rs2 } => Some((rd, r(rs1) << (r(rs2) & 15))),
            Insn::Srl { rd, rs1, rs2 } => Some((rd, r(rs1) >> (r(rs2) & 15))),
            Insn::Sra { rd, rs1, rs2 } => Some((rd, ((r(rs1) as i16) >> (r(rs2) & 15)) as u16)),
            Insn::Slt { rd, rs1, rs2 } => Some((rd, ((r(rs1) as i16) < (r(rs2) as i16)) as u16)),
            Insn::Sltu { rd, rs1, rs2 } => Some((rd, (r(rs1) < r(rs2)) as u16)),
            Insn::Addi { rd, rs1, imm } => Some((rd, r(rs1).wrapping_add(sext(imm as u16, 6)))),
            Insn::Andi { rd, rs1, imm } => Some((rd, r(rs1) & sext(imm as u16, 6))),
            Insn::Lw { rd, rs1, imm } => Some((rd, self.load16(r(rs1).wrapping_add(sext(imm as u16, 6))))),
            Insn::Sw { rs2, rs1, imm } => {
                let (addr, value) = (r(rs1).wrapping_add(sext(imm as u16, 6)), r(rs2));
                self.store16(addr, value);
                None
            }
            Insn::Lbu { rd, rs1, imm } => {
                Some((rd, self.memory[r(rs1).wrapping_add(sext(imm as u16, 6)) as usize] as u16))
            }
            Insn::Sb { rs2, rs1, imm } => {
                let (addr, value) = (r(rs1).wrapping_add(sext(imm as u16, 6)), r(rs2));
                self.store8(addr, value as u8);
                None
            }
            Insn::Ldi { r: rd, imm } => Some((rd, sext(imm, 9))),
            Insn::Ldh { r: rd, imm } => Some((rd, ((imm & 0xFF) << 8) | (r(rd) & 0xFF))),
            Insn::Bz { rs1, off } => {
                if r(rs1) == 0 {
                    next = branch(off);
                }
                None
            }
            Insn::Bnz { rs1, off } => {
                if r(rs1) != 0 {
                    next = branch(off);
                }
                None
            }
            Insn::Jal { rd, off } => {
                next = branch(off);
                Some((rd, pc.wrapping_add(2)))
            }
            Insn::Jalr { rd, rs1, imm } => {
                next = r(rs1).wrapping_add(sext(imm as u16, 6));
                Some((rd, pc.wrapping_add(2)))
            }
        };
        if let Some((rd, value)) = write.filter(|&(rd, _)| rd != 0) {
            self.x[rd as usize] = value;
        }
        self.pc = next;
        Ok(())
    }

    fn state(&self) -> Machine {
        let mut m = Machine::new();
        m.pc = self.pc;
        for (i, &v) in self.x.iter().enumerate() {
            m.set_x(i, v);
        }
        m
    }

    fn read(&mut self, addr: u16) -> u8 {
        self.memory[addr as usize]
    }

    fn writes(&self) -> Vec<(u16, u8)> {
        self.writes.clone()
    }
}
