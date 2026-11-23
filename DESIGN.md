# Design decisions

Each entry is a decision that holds today and the reason for it. Entries
are edited in place when a decision changes.

## OneSpec is for small, simple ISAs

Fixed-width instructions, operands in contiguous bit fields, one word
size, no traps or privilege levels. Within that scope everything is
generated and stays small enough to read in one sitting. Concretely:

- Instructions, words, and addresses are 8, 16, 32, or 64 bits; addresses
  are no wider than words; every register is one word.
- Execution starts at address 0 with every register zero (constant
  registers hold their value); programs are loaded and assembled at 0.
- Instructions are fetched in the same byte order as data.
- Nothing checks alignment: a misaligned fetch or access simply reads or
  writes the bytes at that address.
- Memory reads zero-extend.
- An operand is a label only in the jump forms the assembly section lists.

Why: the value of OneSpec is that a reader can follow every step from spec
to simulator. Large ISAs such as RISC-V need concepts that would make the
framework much bigger; they belong in a separate project (see
`REVISIT.md`).

## The spec is Starlark data

An ISA is a `.bzl` file of plain values built with the constructors in
`onespec/spec.bzl` (`isa`, `regfile`, `fmt`, `field`, `insn`). One macro,
`onespec(name, spec)`, turns it into build targets.

Why: Starlark gives editor support, formatting, `load()`, and functions for
free, so an ISA can define its own helpers (for example "an ALU instruction
that advances pc by 2") without the framework growing features. Passing the
whole spec as one value avoids per-field Bazel targets and the attribute
contortions they need.

Cost: errors point at an instruction or field name, not a Starlark line.

## Validation lives in one place

The constructors only shape data. Every rule about what makes a spec valid
is checked by the OneSpec tool, with a test for each rule.

Why: one place to read, one place to test, and the same checks run no
matter how the spec was written.

## Semantics are a small, explicit language

Each instruction says what it does in one string, e.g.
`rd <- rs1 + imm; pc <- pc + 2`. The language has:

- `place <- expr` to change state (`pc`, a register operand, a state
  register, or `memN[addr]`), `let name = expr` for temporaries, and
  `if cond { ... } else { ... }`. Statements are separated by `;`.
- State registers are an ISA's registers outside its register files,
  such as an interrupt enable (`isa(state = [reg("ie")])`), named
  directly by every instruction.
- Every value is a word, so addresses may be no wider than words. Operand fields read as words: registers by value,
  immediates zero- or sign-extended according to the field's `signed`.
  `memN[addr]` reads N bits and zero-extends.
- Operators: `+ - & | ^ ~ <<`, and comparisons yielding 0 or 1. Anything
  that depends on signedness says so: `>>s`/`>>u`, `<s`/`<u`, `<=s`, and so
  on. A bare `<` or `>>` is an error.
- Comparisons bind loosest, so `a & 1 == 0` means `(a & 1) == 0`.
- Arithmetic wraps. Shifting by the word width or more gives 0 (`<<`,
  `>>u`) or copies of the sign bit (`>>s`).
- All reads see the state from before the instruction. Writes take effect
  together at the end, in statement order.
- `pc` is assigned exactly once on every path. Nothing advances it
  implicitly.
- Memory is not touched again after a memory write on the same path.

The tokens, the operators with their precedence, and the parser that
climbs it live in their own crate, `onespec/expr` (`no_std`, no
dependencies). The semantics language and OSA both build on it: each
plugs in its own operands (`mem16[a]` here, `*p` and calls in OSA) and
builds its own tree, so an operator means the same everywhere and neither
language's syntax leaks into the other's code.

Why: signedness written into operators means no tool has to guess it from
an instruction's name. Reading the old state makes each instruction a pure
function of the previous state, which matches hardware and keeps
generated code simple. Explicit `pc` updates mean the semantics string is
the whole truth.

## The checked spec carries parsed semantics

`onespec check` writes each instruction's semantics a second time, as a
tree (`semantics_tree`) with every name resolved: `pc`, a register operand
and its file, an immediate with its width and signedness, or a `let`
temporary. The format is documented in `onespec/tool/src/sem/json.rs`.

Why: a tool in any language (a JIT, a model in another language, a
compiler backend) can read exactly what an instruction does without
reimplementing the parser or guessing how `a & 1 == 0` groups.

## One generated Rust crate per ISA

`onespec(name, spec)` produces a `no_std` crate named after the ISA:

- `insn`: `Insn`, one enum variant per instruction holding the raw bits of
  its operands, with `encode`, `decode`, and `name`.
- `machine`: `Machine` (one array per register file, one field per state
  register, plus `pc`), the `Bus`
  trait, and endian-aware loads, stores, and instruction fetch.
- `execute`: `Machine::execute` and `Machine::step`, translated from the
  semantics, and `Fault`.
- `asm` and `disasm`: assembly text to `Insn` and back (see the assembly
  section below).
- `sim`: the `Sim` trait and `Reference`, the reference simulator.
- `conformance`: checks any `Sim` against `Reference` (see below).

The `Bus` moves single bytes; the generated code assembles words in the
ISA's byte order. Registers are written through `set_<file>`, which drops
writes to constant registers, so a constant register cannot change.

Why: one crate is one thing to find and depend on, and each module maps
to one part of the spec. A byte-wide bus keeps devices trivial and keeps
byte order in one place: the spec.

## Assembly comes from the templates and the semantics

Each instruction's assembly template (its `custom_asm`, or by default the
mnemonic followed by its operands) is both how it is printed and how it is
parsed. An operand is the text up to the template's next literal (such as
`,` or `(`). Registers are written by alias or as `<file><index>`.
Immediates are expressions: numbers (decimal, `0x`, `0b`) and names joined
by `+ - & | << >>`, evaluated strictly left to right, with no parentheses.
The result is checked against the field's width and signedness.

A name is a label (`loop:`) or a definition (`CONSOLE = 0xff00`, which may
use earlier definitions). An immediate the semantics jump by is special:
`pc <- pc + (off << 1)` makes `off` relative, `pc <- target` makes
`target` absolute. There, a plain number is the field's value, while an
operand naming a symbol is an address, converted to what the field holds.

Data is four directives: `.byte` and `.word` values (expressions, so a
label works: an address table), `.ascii "text"`, and `.zero N`. There is
no alignment directive; data placed after the code needs none.

Why: nothing about assembly syntax is written down twice, and label
handling cannot disagree with what the instruction actually does.
Left-to-right evaluation fits in a few lines and leaves no precedence
rules to remember.

## A program halts by jumping to itself

The generated simulator stops when an instruction leaves `pc` unchanged,
then prints the registers. Program tests compare those against expected
values.

Why: it needs no special instruction and works for every ISA. A program
that is meant to spin forever simply never finishes under test.

## Any simulator plugs in through `Sim`, and is checked against `Reference`

The generated crate defines a `Sim` trait (`load`, `set_state`, `step`,
`state`, `read`, `writes`) and `Reference`, the generated simulator.
Another implementation, hand-written, JIT-compiled, or RTL-backed,
implements `Sim`, and `onespec_conformance_test` checks it against `Reference`:

- a generated corpus: every instruction with edge-case operands (register
  numbers 0, 1, and the last; immediates 0, 1, the extremes, and -1), from
  five register states, with memory holding a byte pattern; one step each;
- programs, run in lockstep.

After every step it compares the step's result, every register, `pc`,
every byte the reference has in memory, and what the step wrote
(`writes`: each byte and its address, in order), and reports the first difference
with the instruction that caused it.

`step` executes exactly one instruction, so that a difference can be
pinned to one. A simulator that runs blocks of code must still be able to
step one instruction at a time.

Why: the reference is generated from the spec, so it is the definition of
the ISA in executable form. Checking other implementations against it,
rather than against hand-written expectations, means they are checked
against the spec itself.

Why `writes`: comparing whole memories costs the address space on every
step, and a device's state cannot be read back at all. The step's writes
cost only themselves, and catch a write anywhere, even one that leaves
the byte as it was: a device sees every write, in order. They are also
what tests observe of devices (see systems). A simulator
that writes without reporting it is caught only where the reference has
memory.

## One target per ISA, everything through a provider

`onespec(name = "iota", ...)` makes `:iota`, which carries
`OneSpecIsaInfo` (the ISA's name, checked spec, reference document,
assembler, and simulator) and forwards the generated crate's Rust
providers. The other rules (`onespec_program`, `onespec_program_test`,
`onespec_conformance_test`) take `isa = ":iota"` and get what they need
from the provider. Rust code depends on `:iota` like on any crate.

Why: a rule that needs the assembler asks the ISA for it, instead of
guessing a target name from a naming convention. A wrong `isa` fails with
a missing provider, not a confusing missing target.

## MMIO devices: a contract, and logic from the spec or by hand

Every device sits on the bus as memory-mapped I/O. A device is two parts:

- Its **contract** (`mmio_contract`, `onespec_mmio_contract`): what the
  bus and programs see. Its size in bytes of address space, its word,
  constants (named offsets), and ports to the outside: values, read
  (inputs) or driven (outputs). It generates a crate with the constants and a
  trait: `read` and `write` a byte at an offset, and one method per port.
- Its **logic**: a Rust library with a type named after the contract that
  implements that trait. A simple MMIO device (`simple_mmio_device`,
  `onespec_simple_mmio_device`) gets both from one spec: state (registers
  and arrays) and what it does on a byte `read` and a byte `write`, in the
  semantics language. Those see `offset`, `value`, and the device's own
  names. Anything else is written by hand against the contract crate and
  joined to it with `onespec_mmio_device`.

Either way, the result is a device target. It provides the contract and
the logic's crate name, and a Rust target that depends on it gets both
crates.

Tests observe a system only from outside its devices: the bus writes each
instruction makes (`Sim::writes`) and the output ports. The bytes written
to a device register, named `<instance>.<CONSTANT>` (`console.DATA`), are
what `expect_writes` checks and what a simulator reports. No device keeps
a history for tests: a test-only device, like the `console` part, keeps
nothing, and the test tooling collects what is written to it.

Input comes the same way, through a device the program reads.
`//onespec/stdin` answers a read of its DATA with the next byte of the
simulator's standard input, in Rust and, through `$fgetc`, in Verilator,
and its STATUS with whether a byte is waiting. A test gives a file
(`stdin`), and both runs of a trace comparison read it; run by hand, the
simulator reads what is typed. Nothing calls into a device from outside
to feed it: like a real UART, it reacts to the program's bus reads.

Why: a bus write is one event in software and in hardware alike, so the
two observe the same thing however often each looks. Earlier, devices had
stream outputs that kept every value sent, which bent device models to
what tests needed.

A system places device targets on an ISA's bus at addresses
(`at(0x0, "ram", ":ram")`). Nothing is special: RAM is a device like a
console, and loading a program writes it over the bus from address 0.
`onespec check-system` reads each device's contract (the rule passes them
in), checks the instance names and the address map, and the system's
crate gets `Devices` (the bus, routing each address with a `match`;
nothing answers elsewhere: reads give 0, writes vanish) and `System`, the
ISA's machine on that bus, which implements `Sim`. Programs built for a
system get its symbols: each device's base and size, and each constant as
an address.

OneSpec's own parts (`ram`, `console`, `gpio`, `timer`, `ticker` in `parts.bzl`) are simple
devices like any other: spec constructors, nothing the framework treats
specially.

Device semantics may not read anything after assigning it, so the
generated code writes immediately instead of copying the device's state
(which for a memory is large). Array elements out of range read as 0 and
ignore writes.

Time passes one tick per instruction: a system's step runs one
instruction, then ticks every device in placement order (or takes an
interrupt instead; see below). A contract's
trait has `tick`, which does nothing unless the logic overrides it; a
simple device may have `tick` semantics, which see its constants, state,
and ports. A timer is just a part whose `tick` counts.

Why: Mrav's lesson. A peripheral's address and behaviour are declared once,
and the bus, the software's constants, and the simulator all follow from
that declaration; nothing is stitched together by hand. The contract is
the seam: a system needs only it to lay out the bus and the symbols, so
generated and hand-written logic plug in the same way, and so does an RTL
model of the same device. One tick per instruction is what a
single-cycle core does, so RTL can keep the same notion of time.

## Interrupts are written in the semantics language

An ISA that takes interrupts says how, in its spec:

```starlark
interrupt = interrupt(when = "ie", then = "epc <- pc; ie <- 0; pc <- 0x2")
```

Before each instruction, if a device's interrupt line is high and `when`
holds, `then` runs, and the instruction that follows is the one at the
`pc` it sets. `when` is an expression and `then` is semantics; both see
`pc` and the ISA's state registers, which is where an ISA keeps an enable
and a return address, and neither touches memory. The checked spec
carries both parsed (`when_tree`, `then_tree`).

A device asks for an interrupt through its line: a contract says it has
one (`irq = True`), and its trait then has `irq()`, which hand-written
logic must implement; a simple device gives the line as an expression
over its state (`irq = "pending"`). A system ORs every line together.
Taking an interrupt is a step of its own: `System::step` takes one when
a line is high and the generated `Machine::interrupt` finds `when`
holding, and otherwise runs an instruction and ticks the devices. No
time passes when an interrupt is taken, and a trace shows it as a line
of its own, at the `pc` it interrupted.

Why: taking an interrupt changes state the way an instruction does, so
it is written the same way and every generator translates it as it
translates instructions. One line and a handler whose address `then`
names is the simplest scheme small CPUs use, and enough for a timer.

## OSA compiles through a small stack-based intermediate form

OSA (OneSpec-A, `onespec/osa`) is one compiler for every ISA. A program
is parsed (statements are OSA's own; operators are the shared ones),
checked, and lowered to an intermediate form of about 20 stack operations:
constants, frame addresses, loads and stores of 8 to 64 bits, the
arithmetic, shift, and comparison operators the semantics language has,
and jumps, calls, and returns. Every other operator lowers to those
(`a >s b` is `b <s a`; `-x` is `0 - x`). Every local lives in its
function's frame, so `&x` works on any of them; a name is visible from
its declaration to the end of its function. Globals (`var` outside a
function) and strings (`"text"`, a `*u8` to its bytes and a 0) are data
after the code; a global starts as 0, a number, a symbol, or a string.

The interpreter (`interp.rs`) runs the intermediate form directly, for any
word width and byte order. It is the reference for what a program does:
each ISA's compiled code must give the same results.

A program may have one `interrupt fn`, with no parameters: what runs
when the program is interrupted. An ISA that takes interrupts gives four
more recipes (see `target.rs`). The program then starts by jumping over
the interrupt's entry, which must be where the ISA takes interrupts: it
saves every register OSA uses, calls the function, restores them, and
returns from the interrupt. `main` runs with interrupts on. The entry
saves `t` and `u` too, since an interrupt can come between two
instructions of one recipe, and nothing is ever kept below `sp`. The
interpreter, which runs programs on bare ISAs, never interrupts them, so
interrupt functions are checked on systems, in simulation and in RTL.

The compiler is `no_std`, depends only on `onespec_expr`, and reads no
files, so it can run in a browser. Multiply and divide are library
functions written in OSA (`arith.osa`), since few small ISAs have
instructions for them.

An ISA opts in with an `osa` section (`osa_target`): six registers by
role (`sp`, `link`, operands `a` and `b`, temporaries `t` and `u`) and a
recipe per operation, as assembly with placeholders. Optional ones make
code smaller: `load_frame` and `store_frame` reach a local directly,
`add_k` and the like take a constant operand, and a recipe that takes a
constant or a label may have narrow versions, for constants that fit in
fewer bits (`frame_s6`: an `addi` for an offset in -32..32) or labels
fewer instructions away (`jump_s9`). One line of assembly is one
instruction, so the generator counts lines to see what is near. The
table of recipes, with what each must do, is `onespec/osa/src/target.rs`;
the spec check rejects unknown, missing, or misused ones. Each such ISA
gets an `<isa>_osa_test`, which runs every recipe on the reference
simulator over edge cases and compares it with the interpreter,
including that nothing else changed: Iota's shifts, which use only the
amount's low 4 bits, needed recipes that turn a shift by 16 or more into
OSA's 0. A recipe must also read exactly the bytes it loads and write
exactly the bytes it stores, each once, since a device on the bus sees
every access; Iota's byte load and store, first done with whole words,
needed `lbu` and `sb`.

Code generation first rewrites each function's operations into others
that do the same in fewer steps (`opt.rs`): constants folded, `x != 0`
as a condition jumping on `x` itself, `x >= k` as `k - 1 < x`, a local's
address pushed after the value stored to it. It is then one recipe per
operation, the operation's stack on the machine stack except at its top:
constants, frame addresses, and loads from them wait until an operation
takes them, then go straight into `a` or `b`, and a result stays in `a`
until its register is needed. A load waits only until the next store or
call, so it reads what it would have. At labels, jumps, and calls the
whole stack is in memory, and the generator tracks its depth, so frame
addresses are known at every point. With `load_frame` and `store_frame`,
a drop leaves `sp` where it is, for the next push to fill, until one of
those or a return. A function that calls nothing keeps `link` in its
register. Only what can run is emitted: functions `main` reaches, and
operations after a jump or return only if a jump reaches them. A program
starts by moving `sp` from 0 to the stack's top, calls `main`, and halts
by jumping to itself (the `halt` recipe) with `main`'s value in `a`.
On a bare ISA, `osa_test` compares that value with the interpreter's,
which puts globals where the compiled program has them, after the code,
so an address compares too. On a system it does not: the interpreter
knows nothing of devices, so a program that reads one would get a wrong
answer from it, and the test checks only the registers and device
writes it is given.

Why: a few stack operations are what each ISA has to supply recipes for,
and each is small enough to check exhaustively. The interpreter gives
every OSA program an answer before any ISA is involved, and recipes are
checked against it, so a compiled program can only be as wrong as an
untested corner.

## A playground is the generated simulator, in WebAssembly

`onespec_playground` generates a small Rust library for an ISA or a
system: it assembles a program (or compiles it from OSA), runs it on the
generated simulator, and reports how it ended. The same library is
tested natively and built as WebAssembly, through a Bazel transition to a
`wasm32` platform. The page passes bytes in and gets text back through
three exported functions; there is no wasm-bindgen, and the server is a
few lines of `std`.

Why: the browser runs exactly the code the tests run, and everything a
playground needs is generated from the spec, like the rest.

## The core in SystemVerilog, checked by its trace

Each ISA's core is generated as SystemVerilog (`<isa>_hw/<isa>_core.sv`):
its registers, a decoder from the formats and encodings, and each
instruction's semantics as combinational logic, computed from the state
before the instruction, the instruction, and the loaded value. A state
machine moves one byte per cycle over the bus, in the ISA's byte order:
fetch, then a load if the semantics read memory, then a store if they
write it, then commit, which raises `retire` for a cycle. Where a fetch
would start, a high `irq` and the interrupt's `when` send the core to
ENTER instead, which commits the interrupt's `then` and raises `entered`
for a cycle; the bus sees no fetch, as simulation fetches nothing when
it takes an interrupt. The spec check
keeps semantics within what that machine does: memory is read at most
once on any path, and never in a branch of `?:` (an `if` decides whether
to load; an expression's branches are both computed); an array is
assigned at most once on any path, as a memory has one write port.

Verilator turns the core and a generated C++ testbench into a program
(`<isa>_rtl`) that prints a trace, one line per instruction retired: its
address, the registers it changed, and the bytes it wrote, in order.
The simulator prints the same with
`--trace`, and `onespec_rtl_test` diffs the two. Every ISA also runs its
whole conformance corpus on the core (`<isa>_rtl_corpus_test`): the
testbench sets each case's registers and `pc` through the core's debug
port, runs one instruction, and prints `pc`, every register, and every
byte of memory that changed, as `<isa>_corpus` prints the reference's.
Every generated module
also passes `verilator --lint-only -Wall`. Verilator is the Bazel Central
Registry's, built from source; it only writes C++, which Bazel compiles
with the testbench and Verilator's runtime library like any C++ target.

Why: the bus moving bytes, as in simulation, keeps one meaning for a
device's semantics in software and hardware. A trace says where the two
first differ, and needs nothing but the testbench and the simulator.

## Devices and systems in SystemVerilog

A simple device becomes a module, `<device>_device`, from its `read`,
`write`, and `tick` semantics, through the same translation as the core:
the bus strobes `read` or `write` for a byte at `offset` (a read answers
on `rdata` within the cycle), and `tick` is the core's `retire`.
Registers update on the clock; an array is written through one port, so
a memory is never copied; an output port is a register.
A contract generates a package of its constants (`<contract>_contract`)
and a skeleton of the module, so a hand-written device in SystemVerilog
starts from the same ports and names; `onespec_mmio_device(rtl = ...)`
carries it beside the Rust logic.

`onespec_system_rtl` builds a system's top module: the core, each device,
and an address decoder from the map. A load port writes the program over
the bus while the core is held in reset, as loading does in simulation.
Device `<inst>`'s ports come out as `io_<inst>_<port>`, and inside the
top every name is prefixed (`dev_`, `sel_`, `rdata_`, `irq_`), so no spec name
clashes with the top's own; a device's interrupt line is its module's
`irq` output, and the lines, ORed, are the core's `irq`; the system check rejects two ports with the
same hardware name. Each program it is given runs on the hardware and on
the system's simulator, and must leave the same trace: every write, and
every change of a level output, on the instruction that made it, then
each level output's final value. For a hand-written device, that
compares its Rust logic with its SystemVerilog. It is a separate rule because every device needs
SystemVerilog, and a hand-written one may not have it yet.

`onespec_flashed_rtl` builds a system that holds one program from the
start, as one SystemVerilog file with no load port, the way an FPGA
bitstream carries its memory contents. What each memory holds comes
from running the devices' own write semantics on the program, as loading
does, so the spec decides where each byte lands; the tool refuses a
program that reaches a hand-written device or changes anything but an
array, since hardware can only start out holding memory. Arrays start
out from an `initial` block, zeroed or flashed, rather than from reset,
as memory blocks do; registers still reset. A flashed device is a module
of its own, `Flashed_<inst>`, holding its part of the image (spec names
are lower case, so no other module has that name).
It is checked like `onespec_system_rtl`: the same trace as the system's
simulator loading the program.

