# Iota

A tiny 16-bit instruction set, specified with OneSpec. The whole
specification is [`iota.bzl`](iota.bzl); everything else is generated
from it.

```bash
bazel build //iota-isa:iota_md                  # the reference document
bazel run //iota-isa:iota_asm -- in.s out.bin   # assemble
bazel run //iota-isa:iota_sim -- out.bin        # run until the program halts
bazel test //iota-isa/...                       # behaviour and program tests
```

A program halts by jumping to itself (`done: jal zero, done`). Programs
in [`programs/`](programs) are tests: each states the registers it
should end with in `BUILD.bazel`.

[`fast/`](fast) is a second, hand-written Iota simulator. It plugs in
through the generated `Sim` trait, and its conformance test checks it
against the generated reference on every instruction and every program.

## Shape

- 16-bit instructions, words, and addresses. Byte-addressed, little-endian;
  loads and stores move words or single bytes.
- 8 registers; `x0` always reads zero.
- 22 instructions in 6 formats; opcodes `0xE`-`0xF` are reserved.

## Why it looks like this

- **8 registers, not 16.** With 16-bit instructions, 3-bit register fields
  leave room for useful immediates and for PC-relative branches that reach
  ±256 instructions.
- **Any 16-bit constant takes two instructions:** `ldi` sets the low byte
  (sign-extended from 9 bits, so small constants take one), `ldh` replaces
  the high byte.
- **Branches test one register against zero.** Comparisons are done with
  `slt`/`sltu` first. This keeps branch offsets long.
- **Fixed field positions.** The opcode is always bits `[15:12]` and `rs1`
  is always bits `[8:6]`, which keeps hardware decoding simple.
- **Byte loads and stores.** Moving a byte as part of a word would also
  read or write its neighbour, which a device sees as an access of its
  own: reading an input's data takes a byte of input.
- **`x0` reads zero**, so moves, negation, and compares against zero need
  no extra instructions.

The register aliases (`ra`, `sp`, `a0`, ...) are a provisional calling
convention.

## The board

[`board/`](board) puts Iota on a board: RAM up to `0xff00`, then a console,
a timer that counts instructions ([`examples/timer.osa`](examples/timer.osa)
reads it), and an input that reads the simulator's standard input
([`examples/echo.osa`](examples/echo.osa) copies it to the console). All four
are OneSpec's ready-made parts, made into device targets in
`board/BUILD.bazel` or taken whole (`//onespec/stdin`);
[`board.bzl`](board/board.bzl) places them. Everything
about the board is generated from that: a simulator of the whole board,
and the symbols programs use (`CONSOLE_DATA`, `RAM_SIZE`, ...). Move the
console in `board.bzl`, and every program follows.

## OSA

Iota's spec also says how OSA, OneSpec's small C-like language, compiles
for it (the `osa` section of `iota.bzl`). [`examples/fib.osa`](examples/fib.osa)
is `fib.s` in OSA, and prints the same:

```bash
bazel build //iota-isa/examples:fib_osa
bazel run //iota-isa/board:board_sim -- $PWD/bazel-bin/iota-isa/examples/fib_osa.bin
```

`hello`, `fib`, and the programs `sum`, `fib`, and `array` each have an
OSA twin beside them, and a `*_diff_test` runs both and checks that they
end the same.

Two things in Iota's recipes are worth a look: its shifts use only the
low 4 bits of the amount, so the shift recipes mask the result to give
OSA's 0 for 16 or more; and its branches reach 256 instructions, so jumps
and calls load the target's address, unless it is near (`jump_s9`). Constants take `ldi` then `ldh`,
or `ldi` alone where they fit (`const_s9`), and locals near `sp` are a
single `lw` or `sw` (`load_frame_s6`, `store_frame_s6`); a shift by a
constant needs no mask (`shl_k`). `bazel test //iota-isa:iota_osa_test`
checks every recipe.

## Playground

```bash
bazel run //iota-isa/board:playground    # then open http://127.0.0.1:8000/
```

Write OSA or assembly in the browser and run it on the board, simulated
by the generated simulator compiled to WebAssembly.

## Hardware

`//iota-isa:iota_sv` is Iota's core in SystemVerilog, generated from
`iota.bzl` like everything else. Every program in `programs/`, and its OSA
twin, runs on it in Verilator and must leave the same trace as on the
simulator (`bazel test //iota-isa/programs:all`; needs Verilator). The
whole board is hardware too: its RAM, console, and timer, generated from
their specs, run every example (`//iota-isa/examples:board_rtl`) and
print exactly what the simulator prints.

The board can also hold a program from the start, as one SystemVerilog
file with nothing to load: Bazel compiles `examples/fib.osa`, assembles
it, and puts it in the RAM's initial contents in
`fib_board_src/iota_board_top.sv`. The board's input device reads the
simulator's standard input, so a real FPGA board would need its own:

```bash
bazel build //iota-isa/examples:fib_board_src   # the one file
bazel run //iota-isa/examples:fib_board         # it, in Verilator
```

## Walkthrough: from a program to a test

Take a program, [`examples/square.s`](examples/square.s):

```asm
# Squares 7 by adding it to itself 7 times.
        ldi  a0, 0          # result
        ldi  a1, 7          # counter
loop:   addi a0, a0, 7
        addi a1, a1, -1
        bnz  a1, loop
done:   jal  zero, done     # halt
```

Assemble it and run it. `bazel run` starts in another directory, so give
absolute paths:

```bash
bazel run //iota-isa:iota_asm -- $PWD/iota-isa/examples/square.s /tmp/square.bin
bazel run //iota-isa:iota_sim -- /tmp/square.bin
```

The simulator runs until the program jumps to itself, then prints every
register:

```
halted after 24 steps: the instruction at 0xa jumps to itself
          pc = 0xa (10)
     x0 zero = 0x0 (0)
     ...
       x3 a0 = 0x31 (49)
```

`--expect a0=49` makes it check a register and fail if it differs. To
watch each step, use the tracer, which lists the program and shows what
every instruction changed:

```bash
bazel run //iota-isa/examples:trace -- $PWD/iota-isa/examples/square.s
```

```
     2  0002  ldi a1, 7             a1: 0x0000 -> 0x0007
     3  0004  addi a0, a0, 7        a0: 0x0000 -> 0x0007
```

To keep the program working, make it a test, as `examples/BUILD.bazel`
does:

```starlark
load("@onespec//onespec:defs.bzl", "onespec_program_test")

onespec_program_test(
    name = "square_test",
    srcs = ["square.s"],
    expect = {"a0": 49},
    isa = "//iota-isa:iota",
)
```

`bazel test //iota-isa/examples:square_test` assembles it and runs it on
the generated simulator. (Inside this repository, `//onespec:defs.bzl`
works too.) With `system = "//iota-isa/board"` instead of `isa`, it runs
on the board, and `expect_writes = {"console.DATA": "square.out"}` checks
what the program wrote to the console.

Finally, a simulator of your own: implement the generated `iota::Sim`
trait (load a program, step, report the state), as [`fast/`](fast) does,
and point `onespec_conformance_test` at it. It runs a generated corpus of
instructions and every program you list on your simulator and on the
reference, step by step, and reports the first difference.

## Examples

[`examples/`](examples) shows Iota running on the board, and the generated
`iota` crate used as a library:

```bash
# The greeting, then the first 25 Fibonacci numbers printed in decimal
# (Iota has no divide). The simulator prints what the console received.
bazel build //iota-isa/examples:hello //iota-isa/examples:fib
bazel run //iota-isa/board:board_sim -- $PWD/bazel-bin/iota-isa/examples/hello.bin
bazel run //iota-isa/board:board_sim -- $PWD/bazel-bin/iota-isa/examples/fib.bin

# A listing and a step-by-step trace of what each instruction changed.
bazel run //iota-isa/examples:trace -- $PWD/iota-isa/programs/array.s
```
