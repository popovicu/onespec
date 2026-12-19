# OneSpec

Write an instruction set once, as data in Bazel Starlark. Bazel generates
everything else from it: the reference document, the encoder and decoder,
the assembler, the disassembler, a simulator, simulators of whole systems
with memory-mapped devices, and the tests that check they all agree.

If a fact about an ISA is written down twice, the two copies can drift
apart. OneSpec keeps exactly one copy.

> [!WARNING]
> OneSpec is an early research project. The spec format and the generated
> APIs will change. It is meant for small, simple ISAs; see `DESIGN.md`.

> [!NOTE]
> This codebase is AI-written. Treat the READMEs as what OneSpec promises,
> and read the code before relying on it for anything that matters.

## What you write

An instruction is its encoding and what it does, in a small language:

```starlark
I = fmt("I", [
    field("op", 4, fixed = True),
    field("rd", 3, regfile = X),
    field("rs1", 3, regfile = X),
    field("imm", 6, signed = True),
])

insn("addi", I, {"op": 0x2}, "rd <- rs1 + imm; pc <- pc + 2", doc = "Add a small constant.")
insn("lw", I, {"op": 0x4}, "rd <- mem16[rs1 + imm]; pc <- pc + 2", custom_asm = "lw {rd}, {imm}({rs1})")
```

From that, `addi a0, a0, 7` assembles, disassembles, runs, and appears in
the reference document, and a broken encoding or a typo in the semantics
fails the build.

## Iota

[Iota](iota-isa) is the demo ISA: 16-bit, 8 registers, 22 instructions,
in the spirit of [Mrav](https://github.com/popovicu/mrav-cpu). Its whole
specification is one file, [`iota-isa/iota.bzl`](iota-isa/iota.bzl).

```
┌──────────────┬──────────────────────────────────────────────┐
│ Arithmetic   │ add sub and or xor sll srl sra slt sltu      │
│ Immediates   │ addi andi ldi ldh                            │
│ Memory       │ lw sw lbu sb                                 │
│ Control      │ bz bnz jal jalr                              │
└──────────────┴──────────────────────────────────────────────┘
```

Iota runs on a [board](iota-isa/board) with RAM and a console. Say hello:

```bash
bazel build //iota-isa/examples:hello
bazel run //iota-isa/board:board_sim -- $PWD/bazel-bin/iota-isa/examples/hello.bin
```

```
  console.DATA = "Hello, Iota!\n"
```

Then try:

```bash
bazel run //iota-isa/board:playground                                # write and run programs in a browser
bazel build //iota-isa:iota_md                                       # the reference document
bazel run //iota-isa/examples:trace -- $PWD/iota-isa/programs/sum.s  # watch every step
bazel test //...                                                     # everything
```

[Iota's README](iota-isa/README.md) walks from a program to a test, and on
to a simulator of your own.

## What you get

For `onespec(name = "iota", spec = IOTA)`:

| Target | What it is |
| --- | --- |
| `:iota` | The ISA: pass it to the other `onespec_*` rules, or depend on it from Rust as the crate `iota`. |
| `:iota_json` | The checked spec as JSON, with every instruction's semantics parsed, for tools in any language. |
| `:iota_md` | The reference document. |
| `:iota_highlight` | Syntax highlighting data for the assembly, for editors and web pages. |
| `:iota_rs` | A `no_std` Rust crate: instructions, a machine model, assembly, disassembly, a reference simulator, and conformance checks. |
| `:iota_asm` | Assembler: `iota_asm in.s out.bin`. |
| `:iota_sim` | Simulator: `iota_sim out.bin --expect a0=55`. |

And rules around them:

- `onespec_program_test`: a program and the registers (or console output)
  it should end with, as a test.
- `onespec_conformance_test`: checks any simulator you write against the
  generated reference, instruction by instruction.
- `osa_binary` and `osa_test`: programs in OSA, a small C-like language
  compiled for any ISA whose spec says how, and checked against OSA's
  own interpreter.
- `onespec_system`: devices on an ISA's bus. A device's behaviour is
  written in its spec or by hand in Rust; ready-made RAM, console,
  GPIO, timer, and an interrupting ticker come with OneSpec. You get a
  simulator of the whole system, the same system in SystemVerilog (run in
  Verilator, and checked to leave the same trace), and the symbols programs
  use (`CONSOLE_DATA = 0xff00`).

[`onespec/README.md`](onespec/README.md) shows how to use each of these on
its own, and how to use OneSpec from another repository.
[`docs/tutorial.md`](docs/tutorial.md) builds a new ISA from nothing, in
a repository of its own; [`docs/reference.md`](docs/reference.md) has
everything to look up; [`AGENTS.md`](AGENTS.md) is for AI agents.

## From Rust

The assembler, the simulators, and the OSA compiler are libraries, and
the command-line tools are thin programs over them. Your own Rust program
can do what they do: compile, assemble, disassemble, and run code on
memory and devices of its own, with no files and no subprocesses. A
compiler back end, a JIT's tests, a debugger, or an emulator in firmware
or a browser starts from the same checked spec as everything else, and
stays in step with it. The libraries are `no_std`.

[`iota-isa/examples/run_osa.rs`](iota-isa/examples/run_osa.rs), whole:

```rust
//! Compiles an OSA program for Iota, assembles it, and runs it, all in
//! this process: the compiler, the assembler, and the simulator are
//! libraries. Usage: `run_osa <program.osa>`.

use iota::{Reference, Sim};
use onespec_osa::driver::{Source, compile};
use onespec_osa::target::Target;
use std::collections::BTreeMap;

fn main() {
    let path = std::env::args().nth(1).expect("usage: run_osa <program.osa>");
    let text = std::fs::read_to_string(&path).expect("cannot read the program");

    // OSA to assembly, as Iota's spec says how.
    let target = Target {
        word_bits: iota::osa::WORD_BITS,
        big_endian: iota::osa::BIG_ENDIAN,
        registers: &iota::osa::REGISTERS,
        recipes: iota::osa::RECIPES,
    };
    let source = Source { name: &path, text: &text };
    let asm = compile(&[source], &BTreeMap::new(), &target, 0).unwrap_or_else(|e| panic!("{e}"));

    // Assembly to machine code.
    let program = iota::asm::assemble(&asm).unwrap_or_else(|(line, e)| panic!("line {line}: {e:?}"));

    // Machine code, run until an instruction jumps to itself.
    let mut sim = Reference::new();
    sim.load(&program);
    loop {
        let pc = sim.state().pc;
        sim.step().expect("not an instruction");
        if sim.state().pc == pc {
            break;
        }
    }
    let result = iota::osa::register(&sim.state(), "a");
    println!("{} bytes; main returned {result}", program.len());
}
```

```bash
bazel run //iota-isa/examples:run_osa -- $PWD/iota-isa/programs/sum.osa
```

```
42 bytes; main returned 55
```

Instructions are values too: `Insn::Addi { rd: 3, rs1: 3, imm: 7 }`
encodes, decodes, and prints as `addi a0, a0, 7`. The
[tutorial](docs/tutorial.md#8-toy-from-rust) uses the crates of a new
ISA, [`trace.rs`](iota-isa/examples/trace.rs) is a tracer built on
Iota's, and [the reference](docs/reference.md#generated-rust-crates)
lists every item.

## Layout

| Path | What it is |
| --- | --- |
| `onespec/` | The framework. Knows nothing about any particular ISA. |
| `onespec/tool/` | The OneSpec tool (Rust): checks a spec and runs the generators. |
| `onespec/expr/` | The expression language, shared by instruction semantics and OSA. |
| `onespec/osa/` | OSA, a small C-like language: its compiler and interpreter. |
| `onespec/testing/` | `tiny` and `wide`, the two ISAs the framework is tested with. |
| `onespec/rtl/` | Running generated SystemVerilog in Verilator. |
| `onespec/web/` | The browser playground. |
| `iota-isa/` | Iota, built with OneSpec's public API only. |
| `docs/` | The tutorial, its ISA (`docs/toy`), and the reference. |

[Kappa](https://github.com/popovicu/kappa-isa), Iota plus interrupts, is an
ISA built from outside this repository.

[`DESIGN.md`](DESIGN.md) records the decisions and why;
[`REVISIT.md`](REVISIT.md) the ones that are provisional, and the work
left for later.

## Build

```bash
bazel build //...
bazel test //...
```

`bazel run //tools:size` prints how many lines each part takes.

Once per clone, enable the commit-size check:

```bash
git config core.hooksPath tools/hooks
```
