//! Hand-checked facts about the generated `wide` crate.

use wide::Insn;

#[test]
fn encodes_fixed_fields_split_around_operands() {
    assert_eq!(Insn::Add { rd: 1, rs1: 2, rs2: 3 }.encode(), 0x0048_C040);
    assert_eq!(Insn::Sltu { rd: 1, rs1: 2, rs2: 3 }.encode(), 0x0048_C041);
}

#[test]
fn encodes_signed_immediates_as_raw_bits() {
    // off = -4 in an 18-bit field.
    assert_eq!(Insn::Blt { rs1: 1, rs2: 2, off: 0x3_FFFC }.encode(), 0x144B_FFFC);
}

#[test]
fn encode_drops_bits_beyond_the_field() {
    assert_eq!(Insn::Add { rd: 0x1F, rs1: 2, rs2: 3 }.encode(), 0x03C8_C040);
}

#[test]
fn operandless_instructions() {
    assert_eq!(Insn::Nop.encode(), 0xFFFF_FFFF);
    assert_eq!(Insn::decode(0xFFFF_FFFF), Some(Insn::Nop));
    assert_eq!(Insn::Nop.name(), "nop");
}

#[test]
fn decodes_known_bits() {
    assert_eq!(Insn::decode(0x144B_FFFC), Some(Insn::Blt { rs1: 1, rs2: 2, off: 0x3_FFFC }));
    assert_eq!(Insn::decode(0x0048_C042), Some(Insn::Sub { rd: 1, rs1: 2, rs2: 3 }));
    // Format R with sub = 63 is unassigned.
    assert_eq!(Insn::decode(0x0048_C07F), None);
}

/// 64 bytes of memory.
struct Ram([u8; 64]);

impl wide::Bus for Ram {
    fn read(&mut self, addr: u32) -> u8 {
        self.0[addr as usize]
    }
    fn write(&mut self, addr: u32, value: u8) {
        self.0[addr as usize] = value;
    }
}

#[test]
fn constant_registers_hold_their_value() {
    let mut m = wide::Machine::new();
    assert_eq!(m.x[15], 0xFFFF_FFFF);
    m.set_x(15, 0);
    m.set_x(14, 7);
    assert_eq!((m.x[15], m.x[14]), (0xFFFF_FFFF, 7));
}

#[test]
fn memory_is_big_endian() {
    use wide::machine::{fetch, load8, load16, store32};
    let mut ram = Ram([0; 64]);
    store32(4, 0x1122_3344, &mut ram);
    assert_eq!(ram.0[4..8], [0x11, 0x22, 0x33, 0x44]);
    assert_eq!(load16(4, &mut ram), 0x1122);
    assert_eq!(load8(7, &mut ram), 0x44);
    assert_eq!(fetch(4, &mut ram), 0x1122_3344);
}

fn run(m: &mut wide::Machine, ram: &mut Ram, insn: Insn) {
    m.execute(insn, ram);
}

#[test]
fn execute_alu() {
    let (mut m, mut ram) = (wide::Machine::new(), Ram([0; 64]));
    m.x[1] = 1;
    m.x[2] = 0xFFFF_FFFF;
    run(&mut m, &mut ram, Insn::Sltu { rd: 3, rs1: 1, rs2: 2 });
    run(&mut m, &mut ram, Insn::Add { rd: 15, rs1: 1, rs2: 1 });
    assert_eq!((m.x[3], m.x[15], m.pc), (1, 0xFFFF_FFFF, 8));
}

#[test]
fn execute_across_register_files_with_signed_immediate() {
    let (mut m, mut ram) = (wide::Machine::new(), Ram([0; 64]));
    m.f[1] = 10;
    m.x[2] = 5;
    run(&mut m, &mut ram, Insn::Fadd { fd: 0, fs: 1, xs: 2, imm: 0x3_FFFD }); // imm = -3
    assert_eq!(m.f[0], 12);
}

#[test]
fn execute_memory() {
    let (mut m, mut ram) = (wide::Machine::new(), Ram([0; 64]));
    m.x[1] = 10;
    ram.0[8] = 0x80;
    run(&mut m, &mut ram, Insn::Lbk { rd: 2, rs1: 1, off: 0xFFE, k: 4 }); // off = -2
    assert_eq!(m.x[2], 0x800);
    m.x[3] = 4;
    m.x[4] = 0xAABB_CCDD;
    run(&mut m, &mut ram, Insn::Sw { rs2: 4, rs1: 3, off: 0 });
    assert_eq!(ram.0[4..8], [0xAA, 0xBB, 0xCC, 0xDD]);
}

#[test]
fn reads_see_the_state_before_the_instruction() {
    let (mut m, mut ram) = (wide::Machine::new(), Ram([0; 64]));
    m.pc = 100;
    m.x[1] = 40;
    run(&mut m, &mut ram, Insn::Jalr { rd: 1, rs1: 1, off: 4, k: 8 });
    assert_eq!((m.pc, m.x[1]), (44, 108));
}

#[test]
fn signed_branch() {
    let (mut m, mut ram) = (wide::Machine::new(), Ram([0; 64]));
    m.x[1] = 0xFFFF_FFFF; // -1
    m.x[2] = 1;
    m.pc = 100;
    run(&mut m, &mut ram, Insn::Blt { rs1: 1, rs2: 2, off: 0x3_FFF8 }); // taken, off = -8
    assert_eq!(m.pc, 92);
    run(&mut m, &mut ram, Insn::Blt { rs1: 2, rs2: 1, off: 0x3_FFF8 }); // not taken
    assert_eq!(m.pc, 96);
}

#[test]
fn step_faults_on_unassigned_encodings() {
    let (mut m, mut ram) = (wide::Machine::new(), Ram([0; 64]));
    assert_eq!(m.step(&mut ram), Err(wide::Fault::Illegal { pc: 0, bits: 0 }));
    ram.0[..4].copy_from_slice(&[0xFF; 4]);
    assert_eq!(m.step(&mut ram), Ok(Insn::Nop));
    assert_eq!(m.pc, 4);
}

#[test]
fn disassembles_through_templates() {
    let text = |i: Insn| i.to_string();
    assert_eq!(text(Insn::Add { rd: 1, rs1: 2, rs2: 15 }), "add x1, x2, x15");
    assert_eq!(text(Insn::Fadd { fd: 0, fs: 2, xs: 2, imm: 0x3_FFFD }), "fadd fa, fc, x2, -3");
    assert_eq!(text(Insn::Lbk { rd: 2, rs1: 1, off: 0xFFE, k: 63 }), "lbk x2, -2(x1), 63");
    assert_eq!(text(Insn::Nop), "nop");
}

#[test]
fn assembles_through_templates() {
    use wide::asm::{AsmError, assemble_line};
    assert_eq!(assemble_line("add x1, x2, x15"), Ok(Insn::Add { rd: 1, rs1: 2, rs2: 15 }));
    assert_eq!(assemble_line("  lbk x2,-2( x1 ),0x3f "), Ok(Insn::Lbk { rd: 2, rs1: 1, off: 0xFFE, k: 63 }));
    assert_eq!(assemble_line("fadd fa, fc, x2, -131072"), Ok(Insn::Fadd { fd: 0, fs: 2, xs: 2, imm: 0x2_0000 }));
    assert_eq!(assemble_line("nop"), Ok(Insn::Nop));
    assert_eq!(assemble_line("mul x1, x2, x3"), Err(AsmError::UnknownInstruction));
    assert_eq!(assemble_line("add x1, x2"), Err(AsmError::Syntax));
    assert_eq!(assemble_line("nop nop"), Err(AsmError::Syntax));
    assert_eq!(assemble_line("add x1, x2, x16"), Err(AsmError::UnknownRegister));
    assert_eq!(assemble_line("add x1, x2, fa"), Err(AsmError::UnknownRegister));
    assert_eq!(assemble_line("lbk x2, 2048(x1), 0"), Err(AsmError::OutOfRange));
    assert_eq!(assemble_line("lbk x2, 0(x1), -1"), Err(AsmError::OutOfRange));
    assert_eq!(assemble_line("lbk x2, 0(x1), 1z"), Err(AsmError::BadNumber));
}

#[test]
fn disassembly_reassembles() {
    use wide::asm::assemble_line;
    let insns = [
        Insn::Add { rd: 1, rs1: 2, rs2: 3 },
        Insn::Fadd { fd: 1, fs: 2, xs: 3, imm: 0x3_FFFF },
        Insn::Jalr { rd: 4, rs1: 5, off: 0x800, k: 9 },
        Insn::Sw { rs2: 1, rs1: 2, off: 7 },
        Insn::Blt { rs1: 1, rs2: 2, off: 0x2_0000 },
        Insn::Nop,
    ];
    for i in insns {
        assert_eq!(assemble_line(&i.to_string()), Ok(i), "{i}");
    }
}

#[test]
fn programs_resolve_labels_and_emit_big_endian_bytes() {
    let source = "
        top: nop            # 0
             blt x1, x2, top  # 4: back 4 bytes
             blt x1, x2, end  # 8: forward 4 bytes
        end:
    ";
    let bytes = wide::asm::assemble(source).unwrap();
    assert_eq!(bytes.len(), 12);
    assert_eq!(bytes[..4], [0xFF; 4]);
    assert_eq!(
        Insn::decode(u32::from_be_bytes(bytes[4..8].try_into().unwrap())),
        Some(Insn::Blt { rs1: 1, rs2: 2, off: 0x3_FFFC })
    );
    assert_eq!(
        Insn::decode(u32::from_be_bytes(bytes[8..].try_into().unwrap())),
        Some(Insn::Blt { rs1: 1, rs2: 2, off: 4 })
    );
}

#[test]
fn program_errors_name_the_line() {
    use wide::asm::{AsmError, assemble};
    assert_eq!(assemble("nop\nblt x1, x2, nowhere"), Err((2, AsmError::UnknownName)));
    assert_eq!(assemble("a: nop\na: nop"), Err((2, AsmError::DuplicateName)));
    assert_eq!(assemble("a = 1\na: nop"), Err((2, AsmError::DuplicateName)));
    assert_eq!(assemble("nop\n\nfoo"), Err((3, AsmError::UnknownInstruction)));
    assert_eq!(assemble("a = b + 1"), Err((1, AsmError::UnknownName)));
    assert_eq!(assemble("sw x1, 1 * 2(x2)"), Err((1, AsmError::BadNumber)));
}

#[test]
fn memory_to_memory_move() {
    let (mut m, mut ram) = (wide::Machine::new(), Ram([0; 64]));
    ram.0[3] = 0x5A;
    m.x[1] = 8;
    m.x[2] = 3;
    run(&mut m, &mut ram, Insn::Mmv { rs2: 2, rs1: 1, off: 1 });
    assert_eq!(ram.0[9], 0x5A);
}

#[test]
fn registers_beyond_the_file_do_not_decode() {
    let fadd = Insn::Fadd { fd: 2, fs: 1, xs: 0, imm: 0 }.encode();
    assert!(Insn::decode(fadd).is_some());
    assert_eq!(Insn::decode(fadd | (3 << 24)), None, "fd = 3");
    assert_eq!(Insn::decode(fadd | (3 << 22)), None, "fs = 3");
}

#[test]
fn instructions_may_share_a_mnemonic() {
    use wide::asm::assemble_line;
    assert_eq!(assemble_line("add x1, x2, x3"), Ok(Insn::Add { rd: 1, rs1: 2, rs2: 3 }));
    assert_eq!(assemble_line("add x1, x2, -5"), Ok(Insn::Addi { rs2: 1, rs1: 2, off: 0x3_FFFB }));
    assert_eq!(Insn::Addi { rs2: 1, rs1: 2, off: 0x3_FFFB }.to_string(), "add x1, x2, -5");
}

#[test]
fn reference_simulator() {
    use wide::{Reference, Sim};
    let program = wide::asm::assemble("add x1, x15, x15\nsw x1, 16(x0)").unwrap();
    let mut sim = Reference::new();
    sim.load(&program);
    sim.step().unwrap();
    sim.step().unwrap();
    assert_eq!((sim.state().x[1], sim.state().pc), (0xFFFF_FFFE, 8));
    assert_eq!([16, 17, 18, 19].map(|a| sim.read(a)), [0xFF, 0xFF, 0xFF, 0xFE]);
    assert_eq!(sim.step(), Err(wide::Fault::Illegal { pc: 8, bits: 0 }));
    sim.load(&program);
    assert_eq!((sim.state(), sim.read(16)), (wide::Machine::new(), 0), "load starts over");
}

#[test]
fn set_state_replaces_registers_and_pc() {
    use wide::{Reference, Sim};
    let mut sim = Reference::new();
    let mut state = wide::Machine::new();
    state.pc = 4;
    state.f[2] = 9;
    sim.set_state(&state);
    assert_eq!(sim.state(), state);
}

#[test]
fn diff_names_what_differs() {
    let a = wide::Machine::new();
    let mut b = a.clone();
    b.pc = 8;
    b.x[3] = 0xFF;
    b.f[1] = 1;
    assert_eq!(
        a.diff(&b),
        ["pc: 0x00000000 vs 0x00000008", "x3: 0x00000000 vs 0x000000ff", "fb: 0x00000000 vs 0x00000001"]
    );
    assert!(a.diff(&a).is_empty());
}

/// The reference simulator with one deliberate bug: after an `add`, `x1`
/// is off by one.
struct OffByOne(wide::Reference);

impl wide::Sim for OffByOne {
    fn load(&mut self, program: &[u8]) {
        self.0.load(program)
    }
    fn set_state(&mut self, state: &wide::Machine) {
        self.0.set_state(state)
    }
    fn step(&mut self) -> Result<(), wide::Fault> {
        let add = wide::machine::fetch(self.0.machine.pc, &mut self.0.memory) & 0xFC00_3FFF == 0x40;
        self.0.step()?;
        if add {
            self.0.machine.x[1] += 1;
        }
        Ok(())
    }
    fn state(&self) -> wide::Machine {
        self.0.state()
    }
    fn read(&mut self, addr: u32) -> u8 {
        self.0.read(addr)
    }
    fn writes(&self) -> Vec<(u32, u8)> {
        self.0.writes()
    }
}

const LOCKSTEP: &str = "
        sltu x2, x0, x15
        add  x1, x2, x2
end:    blt  x15, x0, end
";

#[test]
fn reference_agrees_with_itself() {
    let program = wide::asm::assemble(LOCKSTEP).unwrap();
    assert_eq!(wide::conformance::run_program(&mut wide::Reference::new(), &program, 100), Ok(3));
}

#[test]
fn lockstep_finds_the_first_divergence() {
    let program = wide::asm::assemble(LOCKSTEP).unwrap();
    let mut buggy = OffByOne(wide::Reference::new());
    let divergence = wide::conformance::run_program(&mut buggy, &program, 100).unwrap_err();
    assert_eq!(divergence.to_string(), "step 2: add x1, x2, x2\n  x1: 0x00000002 vs 0x00000003");
}

#[test]
fn corpus_passes_on_the_reference() {
    // 992 operand combinations over 26 instructions, from 5 states each.
    assert_eq!(wide::conformance::run_corpus(&mut wide::Reference::new()), Ok(4960));
}

#[test]
fn corpus_finds_a_bug_programs_miss() {
    let mut buggy = OffByOne(wide::Reference::new());
    let divergence = wide::conformance::run_corpus(&mut buggy).unwrap_err();
    assert_eq!(divergence.to_string(), "from state 0: add x0, x0, x0\n  x1: 0x00000001 vs 0x00000002");
}

/// The reference simulator with one deliberate bug: a store also flips
/// the byte after the last one it writes.
struct StrayWrite(wide::Reference, Option<(u32, u8)>);

impl wide::Sim for StrayWrite {
    fn load(&mut self, program: &[u8]) {
        self.0.load(program)
    }
    fn set_state(&mut self, state: &wide::Machine) {
        self.0.set_state(state)
    }
    fn step(&mut self) -> Result<(), wide::Fault> {
        use wide::Bus;
        self.0.step()?;
        self.1 = None;
        if let Some(last) = self.0.writes().into_iter().map(|(a, _)| a).max() {
            let addr = last.wrapping_add(1);
            let byte = !self.0.memory.read(addr);
            self.0.memory.write(addr, byte);
            self.1 = Some((addr, byte));
        }
        Ok(())
    }
    fn state(&self) -> wide::Machine {
        self.0.state()
    }
    fn read(&mut self, addr: u32) -> u8 {
        self.0.read(addr)
    }
    fn writes(&self) -> Vec<(u32, u8)> {
        self.0.writes().into_iter().chain(self.1).collect()
    }
}

#[test]
fn lockstep_finds_a_write_the_reference_does_not_make() {
    let program = wide::asm::assemble(
        "sb x0, 0x100(x0)
end: jmp end",
    )
    .unwrap();
    let mut buggy = StrayWrite(wide::Reference::new(), None);
    let divergence = wide::conformance::run_program(&mut buggy, &program, 100).unwrap_err();
    assert_eq!(
        divergence.to_string(),
        "step 1: sb x0, 256(x0)\n  writes: [mem[0x00000100]=0x00] vs [mem[0x00000100]=0x00, mem[0x00000101]=0xff]"
    );
}

#[test]
fn expressions() {
    let source = "
        add  x1, x2, 0x108 << 1 & 0xff  # left to right: (0x108 << 1) & 0xff
        sw   x1, 0x100 - 4(x2)          # an expression before a literal of the template
        sw   x1, -0x100(x2)
        sw   x1, top(x2)                # a label's address as an immediate
    top: blt x1, x2, top - 4            # a target address: 4 bytes back
    ";
    let bytes = wide::asm::assemble(source).unwrap();
    let insns: Vec<Insn> =
        bytes.chunks(4).map(|w| Insn::decode(u32::from_be_bytes(w.try_into().unwrap())).unwrap()).collect();
    assert_eq!(
        insns,
        [
            Insn::Addi { rs2: 1, rs1: 2, off: 0x10 },
            Insn::Sw { rs2: 1, rs1: 2, off: 0xFC },
            Insn::Sw { rs2: 1, rs1: 2, off: 0x3_FF00 },
            Insn::Sw { rs2: 1, rs1: 2, off: 16 },
            Insn::Blt { rs1: 1, rs2: 2, off: 0x3_FFFC },
        ]
    );
}

#[test]
fn definitions_and_expressions() {
    let source = "
        BASE = 0x100
        TOP = BASE + 8 << 1      # left to right: (0x100 + 8) << 1
        add  x1, x2, TOP & 0xff  # an expression in an immediate
        sw   x1, BASE - 4(x2)    # and before a literal of the template
        sw   x1, -BASE(x2)
    end: blt x1, x2, end - 4     # a target address: 4 bytes back
    ";
    let bytes = wide::asm::assemble(source).unwrap();
    let insns: Vec<Insn> =
        bytes.chunks(4).map(|w| Insn::decode(u32::from_be_bytes(w.try_into().unwrap())).unwrap()).collect();
    assert_eq!(
        insns,
        [
            Insn::Addi { rs2: 1, rs1: 2, off: 0x10 },
            Insn::Sw { rs2: 1, rs1: 2, off: 0xFC },
            Insn::Sw { rs2: 1, rs1: 2, off: 0x3_FF00 },
            Insn::Blt { rs1: 1, rs2: 2, off: 0x3_FFFC },
        ]
    );
}

#[test]
fn absolute_jumps_take_label_addresses() {
    let bytes = wide::asm::assemble("jmp end\nnop\nend: jmp 1").unwrap();
    let word = |i: usize| u32::from_be_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!(Insn::decode(word(0)), Some(Insn::Jmp { target: 2 }), "end is at 8, the third word");
    assert_eq!(Insn::decode(word(2)), Some(Insn::Jmp { target: 1 }), "a plain number is the field's value");
    // A symbol may name any address; one between words cannot be a target.
    assert_eq!(wide::asm::assemble("X = 6\njmp X"), Err((2, wide::asm::AsmError::Misaligned)));
}

#[test]
fn data_in_programs() {
    use wide::asm::{AsmError, assemble};
    // wide is big-endian; a label on data is its address.
    let program = assemble("jmp end\nmsg: .ascii \"a#b\\n\" # a comment\nbytes: .byte 1, -1, 0x7f\n.zero 1\nptrs: .word msg, ptrs, -2\nend: jmp end").unwrap();
    assert_eq!(&program[4..8], b"a#b\n");
    assert_eq!(&program[8..12], &[1, 0xff, 0x7f, 0]);
    assert_eq!(&program[12..24], &[0, 0, 0, 4, 0, 0, 0, 12, 0xff, 0xff, 0xff, 0xfe]);
    assert_eq!(program.len(), 28);
    for (bad, line, error) in [
        (".byte 256", 1, AsmError::OutOfRange),
        (".word 0x100000000", 1, AsmError::OutOfRange),
        ("nop\n.ascii \"a\"b\"", 2, AsmError::BadString),
        (".ascii \"\\q\"", 1, AsmError::BadString),
        (".ascii \"a\\\\\" # an escaped backslash ends the string\n.align 4", 2, AsmError::UnknownDirective),
        (".align 4", 1, AsmError::UnknownDirective),
        (".word later\n.zero later", 2, AsmError::UnknownName),
    ] {
        assert_eq!(assemble(bad), Err((line, error)), "{bad}");
    }
}
