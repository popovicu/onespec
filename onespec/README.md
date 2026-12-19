# Using OneSpec, layer by layer

Each layer below works on its own: take the one you need and ignore the
rest. Why each layer is the way it is lives in [`DESIGN.md`](../DESIGN.md);
[Iota's README](../iota-isa/README.md) walks through them together.
Every argument, rule, and language is in
[`docs/reference.md`](../docs/reference.md).

```
spec (.bzl) ──onespec check──> checked spec (.json) ──generators──> reference doc (.md)
                                                                    Rust crate ──> assembler, simulator
                                                                                   program tests, conformance tests
device specs ──> device targets ─┐
ISA ─────────────────────────────┴──> system ──> system crate, simulator, symbols
```

## 1. The spec

An ISA is Starlark data, built with the constructors in
[`spec.bzl`](spec.bzl) and loaded from `defs.bzl`: `regfile`, `field`,
`fmt`, `insn`, and `isa`. One macro turns it into targets:

```starlark
load("@onespec//onespec:defs.bzl", "field", "fmt", "insn", "isa", "onespec", "regfile")

R = regfile("r", count = 4, width = 16)
A = fmt("A", [field("op", 4, fixed = True), field("rd", 2, regfile = R), field("rs", 2, regfile = R)])

onespec(
    name = "my_isa",
    spec = isa(
        "my_isa",
        insn_bits = 8,
        word_bits = 16,
        address_bits = 8,
        endian = "little",
        regfiles = [R],
        formats = [A],
        insns = [insn("mov", A, {"op": 0}, "rd <- rs; pc <- pc + 1")],
    ),
)
```

Each instruction's behaviour is one string in the semantics language
(see `DESIGN.md`). The constructors only shape the data; every check
happens when the spec is built.

## 2. The checked spec

`bazel build :my_isa_json` checks the spec and writes it as JSON. Any
mistake (overlapping encodings, a field that doesn't fit, a semantics
error with the position in the string) fails the build here, before
anything else is generated.

The JSON is the spec as written, plus `semantics_tree` for each
instruction: its semantics parsed, with every name resolved. A tool in any
language can read it instead of the `.bzl`; the tree's format is
documented in [`tool/src/sem/json.rs`](tool/src/sem/json.rs).

## 3. The reference document

`bazel build :my_isa_md` writes a Markdown reference: the shape of the
ISA, the registers, each format's bit layout, and every instruction with
its encoding, assembly syntax, and semantics.

`bazel build :my_isa_highlight` writes what a code editor or a web page
needs to color the ISA's assembly: an ordered list of token kinds and
regular expressions, made from the same templates as the assembler. The
expressions have no capture groups and use only syntax JavaScript,
TextMate grammars and Monaco share.

## 4. The Rust crate

`:my_isa` is also a `no_std` Rust crate, named after the spec. Depend on
it from any Rust target:

| Module | What it has |
| --- | --- |
| `insn` | `Insn`, one variant per instruction: `encode()`, `Insn::decode(bits)` |
| `machine` | `Machine` (registers, state registers, and `pc`), the byte-wide `Bus` trait, `fetch` |
| `execute` | `Machine::step(&mut bus)`, `Machine::interrupt()`, and `Fault` |
| `disasm` | `Display` for `Insn`: the assembly text |
| `asm` | `assemble(source)`: a whole program to bytes |
| `sim` | the `Sim` trait, and `Reference`, a simulator with plain memory |
| `conformance` | checks any `Sim` against `Reference` (section 7) |

Every item, and the crates of systems and devices, is in
[`docs/reference.md`](../docs/reference.md#generated-rust-crates).

```rust
use my_isa::{Reference, Sim};

let program = my_isa::asm::assemble("mov r1, r2").unwrap();
let mut sim = Reference::new();
sim.load(&program);
sim.step().unwrap();
assert_eq!(sim.state().pc, 1);
// Instructions here are one byte; prints "mov r1, r2".
println!("{}", my_isa::Insn::decode(program[0]).unwrap());
```

## 5. The assembler and the simulator

```bash
bazel run :my_isa_asm -- $PWD/in.s /tmp/out.bin
bazel run :my_isa_sim -- /tmp/out.bin --expect r1=7 --max-steps 1000
```

Assembly has one instruction per line, written as the reference document
shows it. A line may start with a `label:`; `NAME = value` defines a
symbol; `#` starts a comment. Operands are numbers (decimal, `0x`, `0b`)
or symbols, joined by `+ - & | << >>`, evaluated left to right. Branch and
jump operands that name a label are made relative as the instruction's
semantics require.

The simulator runs until an instruction jumps to itself (how programs
halt), prints every register, and with `--expect` fails if one differs.

To assemble as part of the build, use `onespec_program(name, srcs, isa)`;
it writes `<name>.bin`.

## 6. Program tests

```starlark
onespec_program_test(
    name = "sum_test",
    srcs = ["sum.s"],
    expect = {"r1": 55},
    isa = ":my_isa",
)
```

The test assembles the program, runs it, and checks the registers it
halts with. With `system` instead of `isa`, it runs on a whole system
(section 8), and `expect_writes = {"console.DATA": "out.txt"}` checks the
bytes the program wrote to a device register. `stdin = "in.txt"` gives
the simulator a standard input, which a program reads through an
`//onespec/stdin` device.

## 7. A simulator of your own

Implement the crate's `Sim` trait (`load`, `set_state`, `step`, `state`,
`read`, `writes`) in a Rust library, and check it. `writes` is every
byte the last step wrote, with its address, in order; `sim::Recording`
wraps a `Bus` to record them.

```starlark
onespec_conformance_test(
    name = "fast_conformance_test",
    isa = ":my_isa",
    sim = ":fast",
    new_sim = "fast::Fast::new()",
    programs = ["sum.s"],
)
```

It runs a generated corpus (every instruction with edge-case operands)
and each program step by step on your simulator and on `Reference`, and
fails on the first difference in registers, `pc`, memory, or the
addresses written.

## 8. Devices and systems

A device is a **contract** (what the bus and programs see: size, named
offsets, ports) and **logic** that implements it. There are two ways to
make one:

```starlark
load(
    "@onespec//onespec:defs.bzl",
    "at",
    "onespec_mmio_contract",
    "onespec_mmio_device",
    "onespec_simple_mmio_device",
    "onespec_system",
    "system",
)
load("@onespec//onespec:parts.bzl", "console", "ram")

# Behaviour written in the spec, in the semantics language.
onespec_simple_mmio_device(name = "ram", spec = ram(0xF0))
onespec_simple_mmio_device(name = "console", spec = console())

# Behaviour written by hand: a Rust library against the contract's crate,
# defining a type named after the contract that implements its trait.
onespec_mmio_contract(name = "uart_contract", spec = UART)  # an mmio_contract(...)
rust_library(name = "uart_logic", srcs = ["uart.rs"], deps = [":uart_contract"])
onespec_mmio_device(name = "uart", contract = ":uart_contract", logic = ":uart_logic")
```

[`parts.bzl`](parts.bzl) has ready-made specs (`ram`, `console`, `gpio`, `timer`,
and `ticker`, which asks for an interrupt every so many instructions);
`simple_mmio_device(...)` writes your own. A device with an interrupt
line has `irq = True` in its contract, and an `irq` expression in a simple
device's spec; the system's ISA says what taking an interrupt does
(`isa(interrupt = interrupt(when, then))`). `//onespec/stdin` is a
ready-made device target for test input: reading its DATA takes the next
byte of the simulator's standard input, and its STATUS says whether one
is waiting. `<device>_check` fails to
build if hand-written logic does not implement its contract.

A system places devices on an ISA's bus:

```starlark
onespec_system(
    name = "board",
    isa = ":my_isa",
    spec = system("board", devices = [
        at(0x00, "ram", ":ram"),
        at(0xF0, "console", ":console"),
    ]),
)
```

That gives `:board_sim` (a simulator of the whole system, which also
prints the bytes written to each device register;
`--expect-writes console.DATA=FILE` checks one), `:board_md` (the address map and every device),
`:board_symbols` (`RAM`, `RAM_SIZE`, `CONSOLE_DATA`, ... for programs),
and `:board` as a Rust crate whose `System` implements `Sim`. Programs and
tests built with `system = ":board"` get the symbols.

## 9. OSA programs

OSA (OneSpec-A) is a small C-like language with one compiler for every
ISA whose spec has an `osa` section (`osa_target`: six registers by role
and a recipe per operation, plus optional ones for smaller code; see
`onespec/osa/src/target.rs`). Such an ISA
gets `:my_isa_osa`, the compiler, and `:my_isa_osa_test`, which checks
every recipe on the reference simulator. The compiler is also a Rust library,
`//onespec/osa`; see
[`docs/reference.md`](../docs/reference.md#the-osa-compiler).

```c
fn print(n) {
    if n >=u 10 {
        print(divu(n, 10));
    }
    var console: *u8 = CONSOLE_DATA;
    *console = '0' + modu(n, 10);
}
```

An ISA whose `osa` section has the interrupt recipes (`interrupt_start`,
`interrupt_enter`, `interrupt_exit`, `interrupts_on`; see
`onespec/osa/src/target.rs`) runs programs with an interrupt function,
which runs each time the program is interrupted:

```c
var ticks;
interrupt fn tick() {
    ticks = ticks + 1;
    var ack: *u8 = TICKER_PENDING;
    *ack = 0;
}
```

Values are words; a pointer says what it points at (`*u8`, `*word`);
operators are the semantics language's, signedness included. Globals and
string literals live in memory after the code.

```starlark
load("@onespec//onespec:defs.bzl", "osa_binary", "osa_test")

osa_test(
    name = "print_test",
    srcs = ["print.osa"],
    deps = ["@onespec//onespec/osa:arith"],     # divu, modu, mul
    expect_writes = {"console.DATA": "print.out"},
    stack_top = "RAM + RAM_SIZE",
    system = ":board",
)
```

`osa_binary` compiles and assembles a program into `<name>.bin`;
`osa_test` also runs it: on an ISA, it checks that `main` returns what
OSA's interpreter says it does; on a system, whose devices the
interpreter cannot see, it checks `expect` registers and `expect_writes`. `onespec_diff_test` runs two programs, say an
OSA program and its hand-written assembly, and checks that both halt,
with the same registers or writes to a device register.

## 10. A playground in the browser

```starlark
onespec_playground(
    name = "playground",
    title = "My board",
    system = ":board",                 # or isa = ":my_isa"
    stack_top = "RAM + RAM_SIZE",
    example = "hello.osa",             # what the page starts with
)
```

`bazel run :playground` serves a page on http://127.0.0.1:8000/: write a
program in OSA or assembly, run it on the simulator compiled to
WebAssembly, and see the registers, what was written to each device
register, the program's size, and each level output: where it ended, and
the step at which each change happened.
`:playground_rs` is the same as a Rust library (`report(Mode, source)`),
for tests.

## 11. The core in SystemVerilog

`:my_isa_sv` is the core in SystemVerilog, and `:my_isa_rtl` is it in
Verilator with a testbench: `my_isa_rtl program.bin` prints a trace, one
line per instruction, as `my_isa_sim program.bin --trace` does.

```starlark
onespec_rtl_test(
    name = "sum_rtl_test",
    isa = ":my_isa",
    program = ":sum",      # an onespec_program or osa_binary
)
```

checks that the core retires the same instructions, changing the same
registers, as the simulator. `:my_isa_rtl_corpus_test` runs the whole
conformance corpus on the core, comparing registers and memory.

Simple devices have SystemVerilog too (`:ram_sv`); a hand-written device
starts from its contract's `_sv_skeleton` and passes it as
`onespec_mmio_device(rtl = ...)`. A whole system:

```starlark
onespec_system_rtl(
    name = "board_rtl",
    system = ":board",
    programs = [":hello", ":fib_osa"],
)
```

runs each program on the system's hardware and on its simulator, and
checks the traces, every write included, match. `stdin = {":echo": "in.txt"}`
checks more programs, both runs of each reading the same standard input. Verilator comes from
the Bazel Central Registry.

A system with a program already in its memory, as one SystemVerilog file:

```starlark
onespec_flashed_rtl(
    name = "fib_board",
    system = ":board",
    program = ":fib_osa",
)
```

`:fib_board_src` is the file (`fib_board_src/<system>_top.sv`), with no
load port; `bazel run :fib_board` runs it in Verilator, and
`:fib_board_test` checks it leaves the same trace as the simulator. The
program may only reach simple devices, such as `ram`, and only their
arrays.

## Using OneSpec from another repository

```starlark
bazel_dep(name = "onespec")
git_override(module_name = "onespec", remote = "<this repository>", commit = "<commit>")
```

The generated code needs Rust 1.85 with edition 2024, and the root module
chooses the toolchain, so register the one OneSpec uses (see its
`MODULE.bazel`):

```starlark
bazel_dep(name = "rules_rust", version = "0.70.0")

rust = use_extension("@rules_rust//rust:extensions.bzl", "rust")
rust.toolchain(edition = "2024", versions = ["1.85.0"])
use_repo(rust, "rust_toolchains")

register_toolchains("@rust_toolchains//:all")
```

See `REVISIT.md` for why this is provisional.
