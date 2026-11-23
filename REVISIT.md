# To revisit

Work we have decided to do later, and decisions that are fine for now but
provisional. Delete an entry once it is done or resolved; `DESIGN.md`
records the outcome.

# Planned work

## OSA's code is large

Today: the top of the stack is in registers, constants and frame
addresses are computed where they are used, and optional recipes make
the common cases one instruction. Compiled code is still 2 to 3.5 times
the size of hand-written assembly (Iota's Fibonacci printer: 316 bytes
against 112, from 1846), mostly loads and stores of locals, which all
live in the frame, and calls that pass every argument in memory.

Revisit when: a program no longer fits a system's memory. Keeping locals
and arguments in registers would cut most of the rest.

## RISC-V as a separate project

OneSpec stays aimed at small, simple ISAs and small processors. RISC-V and
its variants get their own project, built with the lessons from OneSpec
rather than by stretching it. What RV32I alone would need beyond OneSpec
today: operands split across several bit ranges (B, J, and S immediates),
sign extension of loaded values, traps for `ecall`, `ebreak`, and illegal
or misaligned accesses, and assembler pseudo-instructions. Extensions add
more: values wider than a word (M), variable-length instructions (C), and
CSRs, privilege modes, and interrupts. Its official tests and reference
simulators (riscv-tests, Spike, Sail) would give it an independent
oracle.

# Provisional decisions

Each says what we do today, why it is good enough, and what would make us
change it.

## Halting

Today: the generated simulator stops when an instruction leaves `pc`
unchanged (a jump to itself). Program tests rely on this.

Good enough because: a loop that waits, for memory to change or for an
interrupt, spans two instructions instead of one
(`onespec/testing/interrupts.s`), which costs a program nothing.

Revisit when: a program legitimately spins on a single instruction, or
an ISA wants an instruction that waits for an interrupt. Likely answer: a
framework notion of "stop" that semantics can express, used by a
dedicated instruction.

## Addresses no wider than words

Today: the checker rejects `address_bits > word_bits`, because semantics
compute every value, `pc` included, as a word.

Revisit when: an ISA needs a wider address space than its data, as
8-bit-data, 16-bit-address designs do. Needs values of more than one
width in the semantics language.

## Devices see single bytes

Today: the bus moves bytes, so a device's `read` and `write` run once per
byte. A word store to a device runs its write semantics once for each
byte, in the ISA's byte order; a device register wider than a byte has to
know which byte lands where, so the same device acts differently on a
big-endian ISA; and side effects (counting, popping a FIFO) happen once per
byte, instruction fetch included.

Revisit when: a device needs registers wider than a byte. The RTL kept
the byte-serial bus, so hardware and simulation still agree on this.

## Toolchain versions from another repository

Today: OneSpec's `MODULE.bazel` pins the Rust toolchain (1.85, edition
2024, which the generated code needs). A repository that depends on
OneSpec as a module, such as Kappa, has the root module's toolchain
choice win, so it registers the same toolchain itself.

Revisit when: a consumer registers the wrong version and gets a confusing
error. Then check the version, or provide the toolchain from OneSpec.
