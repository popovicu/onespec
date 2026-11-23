//! A program on `wide_system`: the system's devices on wide's bus.

use pins_contract::Pins as _;
use uart_contract::Uart as _;
use wide::Sim;
use wide_system::System;

#[test]
fn programs_run_on_the_system_bus() {
    // wide is big-endian: a word stored at a - 3 ends with its low byte at a.
    let program = wide::asm::assemble("sw x2, -3(x1)\nsw x2, -3(x3)\nend: blt x15, x0, end").unwrap();
    let mut system = System::default();
    system.load(&program);
    assert_eq!(&(0..4).map(|a| system.read(a)).collect::<Vec<_>>()[..], &program[..4], "loaded over the bus into mem");
    let mut state = system.state();
    (state.x[1], state.x[2], state.x[3]) = (0x10000, 0x41, 0x10010);
    system.set_state(&state);
    system.step().unwrap();
    assert_eq!(system.writes(), [(0xfffd, 0), (0xfffe, 0), (0xffff, 0), (0x10000, 0x41)], "the last on serial DATA");
    system.step().unwrap();
    assert_eq!(system.devices.pins.leds(), 0x41);
    assert_eq!((system.read(0x10010), system.read(0x20000)), (0x41, 0), "pins OUT, then nothing");
}

#[test]
fn custom_logic_sits_on_the_bus() {
    // As above: the word's low byte lands on uart DATA.
    let program = wide::asm::assemble("sw x2, -3(x1)\nend: blt x15, x0, end").unwrap();
    let mut system = System::default();
    system.load(&program);
    let mut state = system.state();
    (state.x[1], state.x[2]) = (0x10020 + uart_contract::DATA as u32, 0x42);
    system.set_state(&state);
    system.step().unwrap();
    assert_eq!((system.writes().last(), system.devices.uart.count()), (Some(&(0x10020, 0x42)), 1));
}

#[test]
fn devices_tick_once_per_instruction() {
    let program = wide::asm::assemble("nop\nnop\nnop\nend: jmp end").unwrap();
    let mut system = System::default();
    system.load(&program);
    for _ in 0..5 {
        system.step().unwrap();
    }
    assert_eq!(system.devices.timer.count, 5, "three nops and two jumps");
}
