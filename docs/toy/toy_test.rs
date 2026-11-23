//! Toy from Rust: the generated `toy` and `board` crates as libraries.

use toy::{Bus, Insn, Machine, Reference, Sim};

#[test]
fn instructions_are_values() {
    let insn = Insn::Addi { rd: 1, rs: 0, imm: 5 };
    assert_eq!(insn.encode(), 0x1405);
    assert_eq!(Insn::decode(0x1405), Some(insn));
    assert_eq!(insn.to_string(), "addi r1, r0, 5");
    assert_eq!(toy::asm::assemble_line("addi r1, r0, 5"), Ok(insn));
    // Operands are the field's bits: -1 in 8 bits is 0xff.
    assert_eq!(Insn::Addi { rd: 2, rs: 2, imm: 0xff }.to_string(), "addi r2, r2, -1");
}

/// Runs a simulator until an instruction jumps to itself. Returns the
/// state it halts in and every byte written, with its address.
fn run(sim: &mut impl Sim) -> (Machine, Vec<(u16, u8)>) {
    let mut writes = Vec::new();
    loop {
        let pc = sim.state().pc;
        sim.step().unwrap();
        writes.extend(sim.writes());
        if sim.state().pc == pc {
            return (sim.state(), writes);
        }
    }
}

#[test]
fn a_program_made_in_rust() {
    // r1 = 7 * 6, by adding 7 six times, then halt.
    let mut program = vec![Insn::Addi { rd: 2, rs: 0, imm: 7 }];
    program.extend([Insn::Add { rd: 1, rs: 1, rt: 2 }; 6]);
    program.push(Insn::Bz { rs: 0, off: 0 });
    let bytes: Vec<u8> = program.iter().flat_map(|i| i.encode().to_le_bytes()).collect();

    let mut sim = Reference::new();
    sim.load(&bytes);
    assert_eq!(run(&mut sim).0.r[1], 42);
}

/// Memory and a console of our own: anything that is a `Bus`.
struct Board {
    ram: [u8; 0x1000],
    console: String,
}

impl Bus for Board {
    fn read(&mut self, addr: u16) -> u8 {
        self.ram.get(addr as usize).copied().unwrap_or(0)
    }
    fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0xFF00 => self.console.push(value as char),
            _ => self.ram[addr as usize] = value,
        }
    }
}

#[test]
fn a_machine_on_our_own_bus() {
    // Our console is at 0xFF00 too.
    let source = format!("CONSOLE_DATA = 0xFF00\n{}", include_str!("hello.s"));
    let program = toy::asm::assemble(&source).unwrap();
    let mut board = Board { ram: [0; 0x1000], console: String::new() };
    board.ram[..program.len()].copy_from_slice(&program);

    let mut machine = Machine::new();
    loop {
        let pc = machine.pc;
        machine.step(&mut board).unwrap();
        if machine.pc == pc {
            break;
        }
    }
    assert_eq!(board.console, "Hi, Toy!\n");
}

#[test]
fn the_generated_board() {
    // The symbol programs built for the board get from `board.s`.
    let source = format!("CONSOLE_DATA = 0xFF00\n{}", include_str!("hello.s"));
    let mut board = board::System::default();
    board.load(&toy::asm::assemble(&source).unwrap());
    let (_, writes) = run(&mut board);
    let console: String = writes.iter().filter(|w| w.0 == 0xFF00).map(|w| w.1 as char).collect();
    assert_eq!(console, "Hi, Toy!\n");
}
