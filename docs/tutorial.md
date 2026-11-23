# Tutorial: your first ISA

This builds Toy, a 16-bit ISA with four registers and eight instructions,
in a repository of its own. Each step ends with something you can run.
For every argument and rule, see [`reference.md`](reference.md).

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
`build --macos_minimum_os=13.0 --host_macos_minimum_os=13.0` in
`.bazelrc`. With a checkout of OneSpec beside yours,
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

