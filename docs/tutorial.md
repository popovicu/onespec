# Tutorial: your first ISA

This builds Toy, a 16-bit ISA with four registers and eight instructions,
in a repository of its own. Each step ends with something you can run.
For every argument and rule, see [`reference.md`](reference.md).
[`toy/`](toy) holds every file below, built and tested.

## 1. A repository that uses OneSpec

`MODULE.bazel`:

```starlark
module(name = "toy")

bazel_dep(name = "onespec")
git_override(module_name = "onespec", remote = "<OneSpec's repository>", commit = "<commit>")

bazel_dep(name = "rules_rust", version = "0.70.0")

# The generated code needs Rust 1.85 and edition 2024, and the root
# module chooses the toolchain.
rust = use_extension("@rules_rust//rust:extensions.bzl", "rust")
rust.toolchain(edition = "2024", versions = ["1.85.0"])
use_repo(rust, "rust_toolchains")

register_toolchains("@rust_toolchains//:all")
```

Copy OneSpec's `.bazelversion`. On macOS, Verilator needs
`build --macos_minimum_os=11.0 --host_macos_minimum_os=11.0` in
`.bazelrc`. Use 11.0, not later: from 12.0, Rust 1.85 builds proc-macros
that do not load, and the build stops at
``can't find crate for `thiserror_impl` ``. With a checkout of OneSpec
beside yours,
`local_path_override(module_name = "onespec", path = "../onespec")`
replaces `git_override`.

## 2. The spec

`toy.bzl` is the whole ISA:

```starlark
load("@onespec//onespec:defs.bzl", "field", "fmt", "insn", "isa", "regfile")

R = regfile("r", count = 4, width = 16, constants = {0: 0}, doc = "r0 always reads zero.")

RR = fmt("RR", [
    field("op", 4, fixed = True),
    field("rd", 2, regfile = R),
    field("rs", 2, regfile = R),
    field("rt", 2, regfile = R),
    field("fn", 6, fixed = True),
])

RI = fmt("RI", [
    field("op", 4, fixed = True),
    field("rd", 2, regfile = R),
    field("rs", 2, regfile = R),
    field("imm", 8, signed = True),
])

ST = fmt("ST", [
    field("op", 4, fixed = True),
    field("rt", 2, regfile = R),
    field("rs", 2, regfile = R),
    field("imm", 8, signed = True),
])

UP = fmt("UP", [
    field("op", 4, fixed = True),
    field("rd", 2, regfile = R),
    field("pad", 2, fixed = True),
    field("imm", 8),
])

BR = fmt("BR", [
    field("op", 4, fixed = True),
    field("rs", 2, regfile = R),
    field("off", 10, signed = True),
])

def _next(semantics):
    """An instruction that goes on to the next one."""
    return semantics + "; pc <- pc + 2"

def _branch(name, op, cond):
    return insn(name, BR, {"op": op}, "if %s { pc <- pc + (off << 1) } else { pc <- pc + 2 }" % cond)

TOY = isa(
    "toy",
    insn_bits = 16,
    word_bits = 16,
    address_bits = 16,
    endian = "little",
    regfiles = [R],
    formats = [RR, RI, ST, UP, BR],
    insns = [
        insn("add", RR, {"op": 0, "fn": 0}, _next("rd <- rs + rt")),
        insn("sub", RR, {"op": 0, "fn": 1}, _next("rd <- rs - rt")),
        insn("addi", RI, {"op": 1}, _next("rd <- rs + imm")),
        insn("lbu", RI, {"op": 2}, _next("rd <- mem8[rs + imm]"), custom_asm = "lbu {rd}, {imm}({rs})"),
        insn("sb", ST, {"op": 3}, _next("mem8[rs + imm] <- rt"), custom_asm = "sb {rt}, {imm}({rs})"),
        insn("lui", UP, {"op": 4, "pad": 0}, _next("rd <- imm << 8")),
        _branch("bz", 5, "rs == 0"),
        _branch("bnz", 6, "rs != 0"),
    ],
)
```

What to notice:

- A format lists its fields from the most significant bit down, and they
  add up to `insn_bits`. A field is fixed (part of the opcode), a
  register (`regfile = R`), or an immediate.
- An instruction's `encoding` gives a value to every fixed field of its
  format, `pad` included.
- Semantics assign `pc` on every path; nothing advances it for you.
  `_next` and `_branch` are ordinary Starlark functions, so the spec says
  "falls through" once.
- `off << 1`: branch offsets count instructions, which are two bytes.
- Without `custom_asm`, the assembly is the mnemonic and the operands in
  format order: `add r1, r2, r3`, `bz r1, loop`.

## 3. Targets

`BUILD.bazel`:

```starlark
load("@onespec//onespec:defs.bzl", "onespec")
load(":toy.bzl", "TOY")

onespec(name = "toy", spec = TOY, visibility = ["//visibility:public"])
```

```bash
bazel build //:toy_md
```

`bazel-bin/toy.md` is the reference document: each format's bit layout,
and every instruction with its encoding, assembly, and semantics.

## 4. When the spec is wrong

A mistake fails the build, before anything runs. Give `bnz`
the opcode 5 that `bz` has:

```
error: instructions bz and bnz overlap: 0x5000 decodes as both
```

Write `rs < 1` as its condition:

```
error: instruction bnz: semantics: '<' needs a signedness: use '<s' or '<u'
    if rs < 1 { pc <- pc + (off << 1) } else { pc <- pc + 2 }
          ^
```

Leave `_next` off `sub`:

```
error: instruction sub: semantics: pc is not assigned on every path
```

Make `fn` 5 bits wide:

```
error: format RR: fields add up to 15 bits; instructions are 16 bits
```

`bazel build //:toy_json` runs only the check, which is quickest while
writing a spec. A few name clashes with the generated Rust show up only
when building `//:toy`.

## 5. A program

`sum.s`:

```asm
# Adds 1 to 10 into r1.
        addi r1, r0, 0      # sum
        addi r2, r0, 10     # n
loop:   add  r1, r1, r2
        addi r2, r2, -1
        bnz  r2, loop
done:   bz   r0, done       # halt: jump to itself
```

A program halts by jumping to itself. `bazel run` runs in another
directory, so give it absolute paths:

```bash
bazel run //:toy_asm -- $PWD/sum.s /tmp/sum.bin
bazel run //:toy_sim -- /tmp/sum.bin --expect r1=55
```

```
halted after 33 steps: the instruction at 0xa jumps to itself
          pc = 0xa (10)
          r0 = 0x0 (0)
          r1 = 0x37 (55)
          r2 = 0x0 (0)
          r3 = 0x0 (0)
```

With `--expect r1=54` it fails with `expected r1 = 0x36, got 0x37`.
`--trace` prints each instruction's address and the registers it changed.

## 6. A test

```starlark
load("@onespec//onespec:defs.bzl", "onespec", "onespec_program_test")

onespec_program_test(
    name = "sum_test",
    srcs = ["sum.s"],
    expect = {"r1": 55},
    isa = ":toy",
)
```

`bazel test //:sum_test` assembles and runs it. Change the spec and
every program test checks it still does what it did.

## 7. A board

Programs that print need a device to print to. OneSpec's ready-made
parts include RAM and a console. Place them on Toy's bus, in
`board.bzl`:

```starlark
load("@onespec//onespec:defs.bzl", "at", "system")

BOARD = system("board", devices = [
    at(0x0000, "ram", ":ram"),
    at(0xFF00, "console", ":console"),
])
```

and make them targets, adding to `BUILD.bazel`:

```starlark
load("@onespec//onespec:defs.bzl", "onespec_simple_mmio_device", "onespec_system")
load("@onespec//onespec:parts.bzl", "console", "ram")
load(":board.bzl", "BOARD")

onespec_simple_mmio_device(name = "ram", spec = ram(0x1000))

onespec_simple_mmio_device(name = "console", spec = console())

onespec_system(name = "board", isa = ":toy", spec = BOARD)
```

Programs built for the board get its symbols, `bazel-bin/board.s`:

```
RAM = 0x0
RAM_SIZE = 0x1000
CONSOLE = 0xff00
CONSOLE_SIZE = 0x1
CONSOLE_DATA = 0xff00
```

`hello.s` uses one:

```asm
# Prints the text at msg, up to its 0 byte, on the console.
        lui  r1, CONSOLE_DATA >> 8  # r1: the console's address
        addi r2, r0, msg            # r2: the next character's address
loop:   lbu  r3, 0(r2)
        bz   r3, done
        sb   r3, 0(r1)
        addi r2, r2, 1
        bz   r0, loop
done:   bz   r0, done
msg:    .ascii "Hi, Toy!\n"
        .byte 0
```

```starlark
load("@onespec//onespec:defs.bzl", "onespec_program")

onespec_program(name = "hello", srcs = ["hello.s"], system = ":board")
```

```bash
bazel build //:hello
bazel run //:board_sim -- $PWD/bazel-bin/hello.bin
```

```
halted after 50 steps: the instruction at 0xe jumps to itself
          ...
console.DATA = "Hi, Toy!\n"
```

The board's simulator prints the bytes written to each device register.
A test checks them against a file holding `Hi, Toy!` and a newline:

```starlark
onespec_program_test(
    name = "hello_test",
    srcs = ["hello.s"],
    expect_writes = {"console.DATA": "hello.out"},
    system = ":board",
)
```

Move the console in `board.bzl` and `hello.s` follows, through
`CONSOLE_DATA`.

## 8. Toy from Rust

The assembler and the simulators above are thin programs over two Rust
crates, and the crates are yours too: `:toy`, the `no_std` crate `toy`
that `onespec(name = "toy")` made, and `:board`, the crate `board`. A
compiler back end, a debugger, a test generator, or a simulator in
firmware or a browser starts from them.

`toy_test.rs`:

```rust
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
```

What to notice:

- `Insn` has a variant per instruction. Its operands are the bits of their
  fields, so `imm: 0xff` is -1. `encode` and `Insn::decode` convert to and
  from bits, `Display` prints the assembly, and `toy::asm` assembles one
  line or a whole program.
- `Machine` is the registers and `pc`, and `step` runs one instruction on
  any `Bus`: memory, devices, and where they are belong to the bus, which
  is read and written a byte at a time.
- `Sim` is what every simulator of Toy implements: `Reference`, on plain
  memory; the board's `System`, on its devices; and any of yours, which
  `onespec_conformance_test` checks against `Reference`. `writes()` is
  every byte the last step wrote, which is how the console's output shows.
- The test gives `hello.s` the board's `CONSOLE_DATA` itself;
  `onespec_program` does that from `board.s`.

```starlark
load("@rules_rust//rust:defs.bzl", "rust_test")

rust_test(
    name = "toy_test",
    srcs = ["toy_test.rs"],
    compile_data = ["hello.s"],
    edition = "2024",
    deps = [":board", ":toy"],
)
```

```bash
bazel test //:toy_test
```

Building the crate writes its source to `bazel-bin/toy_rs/`, a file per
module, to read: `lib.rs`, `insn.rs`, `machine.rs`, `execute.rs`,
`disasm.rs`, `asm.rs`, `sim.rs`, and `conformance.rs`.

## 9. Hardware

`onespec(name = "toy")` also made Toy's core in SystemVerilog
(`:toy_sv`), and a test that runs every instruction, with edge-case
operands, on that core in Verilator and on the simulator:

```bash
bazel test //:toy_rtl_corpus_test
```

The first run builds Verilator from source, which takes about a minute.
The whole board, in hardware, running `hello` and leaving the same trace
as its simulator:

```starlark
load("@onespec//onespec:defs.bzl", "onespec_system_rtl")

onespec_system_rtl(name = "board_rtl", system = ":board", programs = [":hello"])
```

```bash
bazel test //...
```

## 10. Where next

- **OSA**, the small C-like language, compiles for an ISA whose spec says
  how: six registers by role and a recipe per operation. Toy has only
  three registers that can change, so it cannot; Iota's `osa` section in
  [`iota-isa/iota.bzl`](../iota-isa/iota.bzl) is a complete one, and
  [`onespec/README.md`](../onespec/README.md#9-osa-programs) shows how to
  use it. The compiler is a Rust library too, the crate `onespec_osa`:
  [`run_osa.rs`](../iota-isa/examples/run_osa.rs) compiles, assembles,
  and runs OSA in one process.
- **A simulator of your own** plugs in through the generated `Sim` trait
  and is checked against the reference with `onespec_conformance_test`;
  Iota's [`fast/`](../iota-isa/fast) is one.
- **Devices of your own**: a `simple_mmio_device` written in the
  semantics language, or an `mmio_contract` and logic in Rust.
- **Interrupts**: state registers, an `interrupt(when, then)`, and a
  device with an `irq` line, such as the `ticker` part.
  [Kappa](https://github.com/popovicu/kappa-isa), Iota with interrupts,
  does this from a repository of its own.
- **A playground** in the browser, `onespec_playground`. Its WebAssembly
  needs `extra_target_triples = ["wasm32-unknown-unknown"]` in your
  `rust.toolchain(...)`.
