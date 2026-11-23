# OneSpec, for AI agents

Changing OneSpec itself: follow [`CLAUDE.md`](CLAUDE.md). The rest of
this file is for writing an ISA, a device, a system, or a program with
OneSpec, in this repository or another.

## What to read

1. [`docs/tutorial.md`](docs/tutorial.md): a whole ISA, from an empty
   repository to a board running in Verilator.
2. [`docs/reference.md`](docs/reference.md): every constructor, rule,
   and language, to look things up in.
3. [`iota-isa/iota.bzl`](iota-isa/iota.bzl): a complete spec, OSA
   recipes included, and [`iota-isa/board`](iota-isa/board), a complete
   system.

For what is generated, read the output rather than guessing: for
`onespec(name = "x")`, `bazel-bin/<pkg>/x.md` is the ISA as OneSpec
understood it, and `x_rs_<module>` (`insn`, `machine`, `execute`,
`asm`, `sim`, ...) builds the Rust source of each module.

## How to work

- Change the spec, then `bazel build //<pkg>:<isa>_json`. It runs the
  spec check in seconds, and its errors name the instruction, format, or
  field, with the position in a semantics string. `bazel build //...`
  then catches the few name clashes only the generators see.
- Then `bazel test //...`: program tests, conformance, and RTL.
- `bazel run` runs elsewhere: pass absolute paths
  (`$PWD/prog.s`, `$PWD/bazel-bin/prog.bin`).
- Tools for an ISA (a compiler, a debugger, an emulator, a test
  generator) use its generated crate, `:<isa>`, and the OSA compiler,
  `@onespec//onespec/osa`, from Rust, or `:<isa>_json` from any other
  language. Never re-encode instructions
  or re-implement the semantics by hand; see
  [`docs/reference.md`](docs/reference.md#generated-rust-crates).
- Never edit generated files. Everything comes from the spec, so the fix
  is always in the `.bzl`.

## What OneSpec does not do

Variable-length instructions, sizes other than 8, 16, 32, or 64 bits,
operands split across bit ranges, registers narrower or wider than a
word, addresses wider than words, multiply, divide, and remainder (the
semantics language has no `*`, `/`, `%`), traps, privilege levels, and
alignment checks. A spec that needs one of these cannot be written; say
so rather than working around it. Loads
zero-extend: sign-extend in the semantics if an instruction needs it.

## Mistakes to avoid

- **`pc` is never implicit.** Every path assigns it exactly once:
  `rd <- rs + rt; pc <- pc + 2`. Write a Starlark helper that appends it.
- **No bare `<`, `>`, or `>>`.** Say the signedness: `<s`, `<u`, `>>s`,
  `>>u`.
- **Fields go most significant first** and add up to `insn_bits`. Unused
  bits are a fixed field, and every instruction's `encoding` sets every
  fixed field, padding included.
- **Branch offsets**: if an offset counts instructions, scale it in the
  semantics, `pc <- pc + (off << 1)`. The assembler converts a label
  only for `pc <- pc + off`, `pc <- pc + (off << k)`, `pc <- off`, and
  `pc <- off << k`, from the instruction's own address. Any other shape
  (`pc <- pc + 2 + (off << 1)`) silently assembles the plain address.
- **Halting is a jump to itself** (`done: bz r0, done`). The simulator
  and tests stop there; a program that never does fails at `max_steps`.
- **Templates**: each operand appears once in `custom_asm`, standing
  alone (`{imm}({rs})`, not `r{rs}`), and `#`, `:`, `=` are not allowed.
- **Assembly expressions** have no parentheses and no precedence: left to
  right. No character literals: write `72`, not `'H'`.
- **Memory** in one instruction's semantics: read at most once, never in
  a branch of `?:` (use `if`), and not touched after a write.
- **Devices see bytes.** A word store runs a device's `write` once per
  byte. Printing to the console needs a byte store, or on a
  little-endian ISA a console whose `size` absorbs the rest of the word.
- **Memory at 0.** Programs load at address 0, so a system needs RAM
  there. There is no `.org` or `.align`: put data after the code.
- **`Insn` operands are field bits**: a signed 8-bit `imm` of -1 is
  `Insn::Addi { imm: 0xff, .. }`.
- **Test values are unsigned**: `expect = {"r1": 0xffff}`, not `-1`.
- **OSA needs six different registers** that are not constant
  (`sp`, `link`, `a`, `b`, `t`, `u`), and pointer arithmetic counts in
  elements, as in C.
- **Device instance names** become symbols: `at(0xFF00, "console", ...)`
  gives programs `CONSOLE`, `CONSOLE_SIZE`, and `CONSOLE_DATA`.
