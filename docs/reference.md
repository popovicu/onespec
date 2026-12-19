# Reference

Everything you can write, to look up. How to use each piece is in
[`onespec/README.md`](../onespec/README.md); why it is that way, in
[`DESIGN.md`](../DESIGN.md). Load every name below from
`@onespec//onespec:defs.bzl`, except the parts, from
`@onespec//onespec:parts.bzl`.

The constructors only shape data. Every rule is checked when the spec is
built, and a broken rule fails the build with a message naming the
instruction, format, or field. A few names are checked only when the
Rust crate is generated: an operand named like something the generated
code defines (`next`, `bus`, `insn`, `reg`, `load16`, ...), two
instructions whose names are the same in PascalCase, and device,
system, and instance names that are not lower snake case.

## ISA constructors

### `isa(name, *, insn_bits, word_bits, address_bits, endian, regfiles, formats, insns, state = [], interrupt = None, osa = None, doc = "")`

| Argument | What it is |
| --- | --- |
| `name` | The ISA's name, an identifier. It names the generated Rust crate. |
| `insn_bits`, `word_bits`, `address_bits` | 8, 16, 32, or 64. Every instruction is `insn_bits` wide; `address_bits` may not exceed `word_bits`. |
| `endian` | `"little"` or `"big"`: the byte order of data and of instruction fetch. |
| `regfiles`, `formats`, `insns` | Lists of `regfile`, `fmt`, and `insn` values. |
| `state` | `reg(...)` values: one-word registers outside the register files, named directly by semantics, such as an interrupt enable. Lower snake case. |
| `interrupt` | `interrupt(...)`: how the ISA takes an interrupt. |
| `osa` | `osa_target(...)`: how OSA compiles for the ISA. |
| `doc` | Text for the reference document. |

Execution starts at address 0, with every register 0, constant registers
at their value, and state registers at their `reset`. Programs are
loaded and assembled at 0, so a system needs memory there. An
instruction word that decodes as no instruction stops the simulator
with a fault (`Illegal { pc, bits }`).

### `regfile(name, *, count, width, aliases = [], constants = {}, doc = "")`

`count` registers of `width` bits, which must be `word_bits`. Assembly
and tests name register `i` as `<name><i>` (`r0`) and by `aliases[i]`;
give one alias per register or none. `constants = {0: 0}` makes
register 0 always read 0 and ignore writes. Every register name, alias
included, is unique across register files.

### `fmt(name, fields, *, doc = "")`

An instruction format: its fields from the most significant bit down,
adding up to exactly `insn_bits`. Each field is a contiguous range of
bits.

### `field(name, width, *, fixed = False, regfile = None, signed = False)`

Exactly one of:

| Kind | Written | Semantics read it as |
| --- | --- | --- |
| Fixed | `fixed = True` | Not readable: its value, set by each instruction's `encoding`, identifies the instruction. |
| Register | `regfile = R` | The register's value; assignable. Its width must index every register of `R`. |
| Immediate | neither | A word: zero-extended, or sign-extended with `signed = True`. At most `word_bits` wide. Not assignable. |

### `insn(name, format, encoding, semantics, *, custom_asm = None, doc = "")`

| Argument | What it is |
| --- | --- |
| `name` | The mnemonic. |
| `format` | The `fmt` value. |
| `encoding` | `{fixed field: value}`, for every fixed field of the format and nothing else. |
| `semantics` | What it does, in the [semantics language](#the-semantics-language). |
| `custom_asm` | The assembly template, with `{field}` for each operand exactly once. Default: the mnemonic, then the operands in format order, separated by `, `. A placeholder stands alone (`{imm}({rs})` works, `r{rs}` does not), and `#`, `:`, `=` are not allowed. |

No two instructions may both decode one instruction word.

### `reg(name, *, reset = 0)`

A one-word register: an ISA's state register, or a simple device's.

### `interrupt(*, when, then)`

Before each instruction, if a device's interrupt line is high and the
expression `when` is not 0, the semantics `then` run instead of an
instruction, and must assign `pc`. Both see `pc` (the instruction that
would have run) and the state registers, and neither touches memory.

```starlark
interrupt(when = "ie", then = "epc <- pc; ie <- 0; pc <- 0x2")
```

### `osa_target(*, sp, link, a, b, t, u, recipes)`

The six registers OSA uses, by role, named as in assembly: six
different registers, none constant. `recipes` is `{operation: assembly}`;
see [OSA recipes](#osa-recipes).

## Device and system constructors

### `mmio_contract(name, *, size, word_bits = 32, consts = {}, ports = [], irq = False, doc = "")`

What the bus and programs see of a device: `size` bytes of address
space, named offsets `consts` (programs see `<INSTANCE>_<NAME>`),
`ports` to the outside, and with `irq = True` an interrupt line. Its
logic is a Rust library (see `onespec_mmio_device`).

### `simple_mmio_device(name, *, size, word_bits = 32, consts = {}, state = [], ports = [], read = "value <- 0", write = "", tick = "", irq = "", doc = "")`

A device whose whole behaviour is in its spec, in the semantics
language. `state` is `reg` and `array` values.

| Semantics | Runs | Sees |
| --- | --- | --- |
| `read` | On every byte the bus reads. Assigns `value`, the byte read. | `offset` (within the device), constants, state, input ports |
| `write` | On every byte the bus writes. | `offset`, `value` (the byte written), constants, state, input ports |
| `tick` | Once per instruction, after it. | constants, state, ports |
| `irq` | An expression: the interrupt line, high while not 0. Empty: no line. | constants, state, ports |

A word store to a device runs `write` once per byte, in the ISA's byte
order. Device semantics may not read anything after assigning it. Array
elements out of range read 0 and ignore writes.

### `array(name, bits, count)`, `port(name, bits, *, input = False)`

An array of a simple device: `count` elements of `bits`, all 0 after
reset. A port: an output (assigned, holds its last value) or, with
`input = True`, an input (read). Ports are 8, 16, 32, or 64 bits, at
most the device's word.

### `system(name, *, devices, doc = "")`, `at(base, name, device)`

A system places device targets on an ISA's bus: `at(0xFF00, "console",
":console")` puts the device target `:console` at `0xFF00`, as the
instance `console`. Devices may not overlap or run past the address
space. Addresses no device answers read 0 and ignore writes.

### Parts

| Part | Constants | What it does |
| --- | --- | --- |
| `ram(size, *, name = "ram")` | | `size` bytes of memory. |
| `console(*, name = "console", size = 1)` | `DATA` | Keeps nothing; tests check the bytes written to `DATA`. |
| `timer(*, name = "timer", bits = 32)` | `COUNT` | Counts instructions; writing any byte sets it to 0. |
| `ticker(period, *, name = "ticker")` | `PENDING` | Asks for an interrupt every `period` instructions; reading `PENDING` says whether it asks, writing it acknowledges. |
| `gpio(*, name = "gpio")` | `OUT`, `IN` | Eight output pins, written at `OUT`; eight input pins, read at `IN`. |

`@onespec//onespec/stdin` is a ready-made device target: reading `DATA`
takes the next byte of the simulator's standard input; `STATUS` reads
whether one is waiting.

## The semantics language

Instructions, interrupts, and simple devices say what they do in it.

```
if rs == 0 { pc <- pc + (off << 1) } else { pc <- pc + 2 }
```

**Statements**, separated by `;` (a trailing `;` is fine):

| Statement | Meaning |
| --- | --- |
| `place <- expr` | Change state. |
| `let name = expr` | A temporary, visible to the statements after it. |
| `if cond { ... } else { ... }` | `else` is optional, and may be followed by another `if`. |

**Places** are `pc`, a register operand, a state register, and
`memN[addr]` (N bits at `addr`, a multiple of 8, at most a word). In a
device: its registers, an array element `name[i]`, an output port, and
in `read`, `value`.

**Expressions** are numbers (`10`, `0x1f`, `0b101`, `1_000`, `'a'`),
names, `memN[addr]` (zero-extended), `name[i]`, `-x`, `~x`, `(x)`,
`c ? a : b` (loosest of all), and these binary operators, tightest
first:

| Binds | Operators |
| --- | --- |
| 6 | `+` `-` |
| 5 | `<<` `>>u` `>>s` |
| 4 | `&` |
| 3 | `^` |
| 2 | `|` |
| 1 | `==` `!=` `<s` `<u` `<=s` `<=u` `>s` `>u` `>=s` `>=u` |

Comparisons give 1 or 0, and cannot be chained: `a & 1 == 0` is
`(a & 1) == 0`. There is no `*`, `/`, or `%`. Anything that depends on
signedness says which: a bare
`<` or `>>` is an error. Every value is one word. Arithmetic wraps;
shifting by the word width or more gives 0 (`<<`, `>>u`) or copies of
the sign bit (`>>s`).

**Rules** the check enforces:

- Every read sees the state from before; the writes happen together at
  the end, in order.
- `pc` is assigned exactly once on every path, in instructions and
  interrupts. Nothing advances it otherwise.
- Nothing is assigned twice on one path. An array is assigned at most
  once on a path, whatever the element: it has one write port.
- On any path, memory is read at most once, never in a branch of
  `?:` (use `if`), and not touched again after it is written.
- Fixed fields and output ports cannot be read; immediates, constants,
  `let` names, input ports, and `offset` cannot be assigned. In `read`,
  `value` cannot be read; in `write`, it cannot be assigned.

## Assembly

One instruction or directive per line, written as the instruction's
template says.

| Written | Meaning |
| --- | --- |
| `# text` | A comment, to the end of the line. |
| `loop:` | A label: the address of what follows. It may share a line with an instruction. |
| `NAME = expr` | A definition; it may use earlier ones. A system's symbols are definitions. |
| `.byte 1, 2` / `.word msg, 0x10` | Bytes, or words in the ISA's byte order; values are expressions, so a label gives an address table. |
| `.ascii "Hi\n"` | The bytes of a string; `\n \t \r \0 \\ \"` are escapes. No 0 is added. |
| `.zero 8` | Zero bytes. |

Registers are written `<file><index>` or by alias. An immediate is an
expression: numbers (decimal, `0x`, `0b`) and names, each optionally
negated with `-`, joined by `+ - & | << >>`, evaluated strictly left to
right, with no parentheses; shift amounts are 0 to 63. The result must
fit the field as the field reads it: -128..127 for a signed 8-bit
field, 0..255 for an unsigned one. `.byte` and `.word` take either.

Where an instruction jumps by an immediate, a name (a label or any
other symbol) is an address, which the assembler converts to what the
field holds. It reads how from the `pc` assignment, at the top level or
inside `if`, which must have one of these shapes:

| Semantics | The field holds |
| --- | --- |
| `pc <- pc + off`, `pc <- off + pc`, `pc <- pc + (off << k)` | The distance from the instruction's own address, shifted right by `k`. |
| `pc <- off`, `pc <- off << k` | The address, shifted right by `k`. |

Any other shape, such as `pc <- pc + 2 + (off << 1)` or one through a
`let`, makes a name its plain address, with no error. A plain number is
the field's value as it stands.

There is no `.org` or `.align`: data before code shifts the code after
it, so put data after the code.

Errors name the file and line: `sum.s:3: OutOfRange`. The kinds are
`UnknownInstruction`, `Syntax`, `UnknownRegister`, `BadNumber`,
`OutOfRange`, `UnknownName`, `DuplicateName`, `Misaligned`, `TooLong`,
`UnknownDirective`, and `BadString`.

## OSA

A small C-like language with one compiler for every ISA that has an
`osa` section.

```c
var count;                          // a global word, starting at 0
var greeting: *u8 = "hello\n";

fn puts(s: *u8) {
    var out: *u8 = CONSOLE_DATA;    // a system's symbol
    while *s != 0 {
        *out = *s;
        s = s + 1;
    }
}

fn main() {
    var buf: word[4];
    buf[0] = 7;
    puts(greeting);
    return buf[0];
}
```

- **Program**: globals (`var`) and functions (`fn`), in any order. It
  starts at `main`; what `main` returns ends up in the `a` register.
  `//` starts a comment.
- **Types**: a plain variable is a word. A pointer says what it points
  at: `*word`, `*u8`, `*u16`, `*u32`, `*u64` (each width needs its load
  and store recipes). An array, `u8[16]` or `word[4]`, takes no initial
  value (a global one starts zeroed); its name is its address. A
  global starts as a number, a symbol, or a string. Parameters are words
  or pointers.
- **Statements**: `var x: ty = e;`, `x = e;`, `*p = e;`, `p[i] = e;`,
  `if c { } else { }` (with `else if`), `while c { }`, `break;`,
  `return e;` or `return;`, and a call on its own.
- **Expressions**: numbers, `'a'`, `"text"` (a `*u8` to its bytes and a
  0), names, calls, `*p`, `&x`, `p[i]` (the same as `*(p + i)`), and the
  semantics language's operators, signedness included. Pointer
  arithmetic counts in elements, as in C: write the pointer first, `p + n`.
- **Interrupts**: at most one `interrupt fn name() { }`, with no
  parameters, which runs each time the program is interrupted. The ISA
  needs the interrupt recipes, and its `interrupt`'s `then` must jump
  to the code right after `interrupt_start`.
- **Library**: `@onespec//onespec/osa:arith` has `mul(a, b)`,
  `divu(n, d)`, `modu(n, d)`, and `divmod(n, d, rem)`, unsigned.

### OSA recipes

Each recipe is assembly, one instruction per line, in which `{a}`,
`{b}`, `{t}`, `{u}` stand for those registers, `{k}` for a constant, and
`{label}` for a label. A recipe does what its meaning says and may change
`t`, `u`, and its result, nothing else. `{a}` may be played by another
register: `push`, `pop`, `load_frame`, and `store_frame` must work with
`a`, `b`, and `link` as `{a}`; `const`, `frame`, and the loads with `a`
and `b`. `{k}` is an unsigned word (-4 is 65532 on 16 bits), except in
narrow versions, which take it signed. The full table, with each meaning, is
`RECIPES` in [`onespec/osa/src/target.rs`](../onespec/osa/src/target.rs).

| Recipes | Required |
| --- | --- |
| `const` `frame` `adjust_sp` `move` `push` `pop` | yes |
| `load8` `store8`, and the loads and stores of the word's width | yes |
| other widths: `load16` ... `store64` | for pointers to them |
| `add` `sub` `and` `or` `xor` `shl` `shru` `shrs` `eq` `lts` `ltu` | yes |
| `jump` `branch_zero` `call` `return` `halt` | yes |
| `load_frame` `store_frame` `add_k` `and_k` `shl_k` `shru_k` `shrs_k` | no: smaller code |
| `interrupt_start` `interrupt_enter` `interrupt_exit` `interrupts_on` | for `interrupt fn` |

A recipe that takes `{k}` or `{label}` may also have narrow versions,
named `<recipe>_s<bits>`: `frame_s6` is `frame` for a constant that fits
6 signed bits, `jump_s9` is `jump` for a label within 256 instructions
back or 255 ahead. The compiler picks the narrowest that fits. Each ISA
with recipes gets `<isa>_osa_test`, which runs every recipe on the
reference simulator and compares it with OSA's interpreter.

## Bazel rules

Every rule takes the common attributes (`visibility`, `tags`, `size`,
...). `isa` is an `onespec` target; `system` an `onespec_system` target,
whose symbols the programs get. Where a rule takes either, give one.

| Rule | Arguments | Makes |
| --- | --- | --- |
| `onespec` | `name`, `spec` (an `isa`) | The ISA; see below. |
| `onespec_program` | `srcs`, `isa` or `system` | `<name>.bin`, the sources assembled in order. |
| `onespec_program_test` | `srcs`, `isa` or `system`, `expect`, `expect_writes`, `stdin`, `max_steps` | A test that the program halts within `max_steps` (default 100000), with registers as in `expect` (`{"r1": 55}`: any register, alias, state register, or `"pc"`, with an unsigned value, `0xffff` rather than `-1`) and the bytes written to device registers as in `expect_writes` (`{"console.DATA": "out.txt"}`). |
| `onespec_conformance_test` | `isa`, `sim`, `new_sim`, `programs`, `system` | A test of the Rust simulator `sim` (`new_sim`: an expression making one) against the reference. |
| `onespec_mmio_contract` | `spec` (an `mmio_contract`) | The contract; the crate `<contract>_contract`; `_sv_package` and `_sv_skeleton`. |
| `onespec_mmio_device` | `contract`, `logic`, `rtl` | A device from hand-written logic: a Rust library defining a type named after the contract (`uart` → `Uart`) that implements its trait; `rtl` is its SystemVerilog. `<name>_check` fails to build if it does not. |
| `onespec_simple_mmio_device` | `spec` (a `simple_mmio_device`) | A device; `_contract`, `_logic`, `_sv`, `_sv_lint_test`. |
| `onespec_system` | `isa`, `spec` (a `system`) | The system; see below. |
| `osa_library` | `srcs`, `deps` | OSA sources for programs to depend on. |
| `osa_binary` | `srcs`, `deps`, `isa` or `system`, `stack_top` | `<name>.s` and `<name>.bin`. `stack_top` is an expression, such as `"RAM + RAM_SIZE"`; `"0"` (the default) is the top of memory. |
| `osa_test` | as `osa_binary`, and `expect`, `expect_writes`, `stdin`, `max_steps` | On an ISA: that `main` returns what OSA's interpreter says, and `expect`. On a system: `expect` and `expect_writes`. `stdin` needs a system. |
| `onespec_diff_test` | `programs` (two), `compare`, `isa` or `system` | Both programs halt, alike in `compare`: register names or `device.REGISTER`. |
| `onespec_rtl_test` | `isa`, `program` | The core in Verilator retires the same instructions, changing the same registers, as the simulator. |
| `onespec_system_rtl` | `system`, `programs`, `stdin` | The system in SystemVerilog, `_src`, `_lint_test`, and `<name>_<program>_test`: the same trace, every write included, as the simulator. `stdin` is `{program: file}`: more programs, not in `programs`, each run reading `file`. |
| `onespec_flashed_rtl` | `system`, `program`, `stdin` | One SystemVerilog file with the program already in memory, `_src`; `_test` checks its trace. |
| `onespec_playground` | `title`, `isa` or `system`, `stack_top`, `example` | `bazel run` serves a page on http://127.0.0.1:8000/ to write and run programs. |

`onespec(name = "toy", ...)` makes:

| Target | What it is |
| --- | --- |
| `:toy` | The ISA for the other rules, and the Rust crate `toy` (named after the spec). |
| `:toy_json` | The checked spec (`toy.json`); building it runs only the check. |
| `:toy_md` | The reference document (`toy.md`). |
| `:toy_highlight` | Syntax highlighting data (`toy_highlight.json`): `tokens`, each a `kind` (`comment`, `string`, `directive`, `label`, `mnemonic`, `register`, `number`, `invalid`, `name`) and a `regex`. At each position, the first that matches wins; if none does, skip a character. |
| `:toy_asm` | `toy_asm <in.s>... <out.bin>`: the sources, in order, as one program. |
| `:toy_sim` | `toy_sim <program.bin> [--max-steps N] [--trace] [--expect NAME=VALUE]...`: runs until an instruction jumps to itself. |
| `:toy_sv`, `:toy_rtl` | The core in SystemVerilog (`toy_core`), and in Verilator: `toy_rtl program.bin` prints a trace. |
| `:toy_rtl_corpus_test` | The conformance corpus on the core and on the reference, compared. |
| `:toy_osa`, `:toy_osa_test` | With an `osa` section: the compiler, and the check of every recipe. |

`onespec_system(name = "board", ...)` makes `:board` (for the other
rules, and the Rust crate `board`, whose `System` implements `Sim`),
`:board_json`, `:board_md` (the address map and every device),
`:board_sim` (which also prints the bytes written to each device
register; `--expect-writes DEVICE.REGISTER=FILE` checks one), and
`:board_symbols` (`board.s`: each device's base and size, as `CONSOLE`
and `CONSOLE_SIZE`, and each constant's address, as `CONSOLE_DATA`).

## Generated Rust crates

Every crate is `no_std` and needs only `alloc`; the playground runs them
in WebAssembly. Below, `A`, `W`, and `T` are the address, word,
and instruction types: `u8`, `u16`, `u32`, or `u64`, as `address_bits`,
`word_bits`, and `insn_bits` say. The generated source,
`bazel-bin/<pkg>/toy_rs/<module>.rs`, is the last word.

### The ISA crate

`:toy` is the crate `toy`. Its root re-exports `Insn`, `Machine`,
`Bus`, `Fault`, `Sim`, and `Reference`.

| Item | What it is |
| --- | --- |
| `insn::Insn` | A variant per instruction, its name in PascalCase (`addi` is `Addi`), with a field per operand. An operand holds its field's bits, in the narrowest unsigned type that fits them: a signed 8-bit `imm` of -1 is `0xff`. |
| `Insn::encode(self) -> T` | The bits. Operand bits beyond their field's width are dropped, so `-1i8 as u8` works. |
| `Insn::decode(bits: T) -> Option<Insn>` | `None` if no instruction matches, or a register operand is past the file's `count`. |
| `Insn::name(self)` | The mnemonic. |
| `Display for Insn` | The assembly, with signed operands signed. A jump's operand prints as its field's value, not a label. |
| `disasm::R_NAMES` | Each register's assembly name, by index; one constant per register file, named after it. |
| `machine::Machine` | `pc: A`; an array per register file, named after it (`r: [W; 4]`); and a `W` field per state register. |
| `Machine::new()`, `Default` | Everything zero, but constant registers and the reset values of state registers. |
| `Machine::set_r(i, value)` | Writes a register, ignoring constant ones. One per register file. |
| `Machine::diff(&other)` | A `name: ours vs theirs` line per register that differs. |
| `machine::Bus` | `read(addr: A) -> u8` and `write(addr: A, value: u8)`: memory and devices, a byte at a time. |
| `machine::fetch`, `load8`, `store8`, ... | The instruction at an address, and loads and stores of 8 bits up to a word, over a `Bus` in the ISA's byte order. |
| `Machine::step(&mut bus) -> Result<Insn, Fault>` | Fetches, decodes, and executes the instruction at `pc`, and returns it. |
| `Machine::execute(insn, &mut bus)` | Executes `insn` as if it were at `pc`, without fetching it. |
| `Machine::interrupt() -> bool` | Takes an interrupt if `when` holds, doing `then`, and says whether it did. Always `false` without `interrupt`. |
| `Fault` | `Illegal { pc, bits }`: the bits at `pc` are not an instruction. |
| `asm::assemble(source) -> Result<Vec<u8>, (usize, AsmError)>` | A whole program, as `toy_asm`; an error comes with its line, from 1. |
| `asm::assemble_line(text) -> Result<Insn, AsmError>` | One instruction, with no symbols. |
| `asm::assemble_at(text, pc, &symbols)` | One instruction at `pc`; `symbols: &dyn Fn(&str) -> Option<i128>` gives each name's value. |
| `asm::AsmError` | `UnknownInstruction`, `Syntax`, `UnknownRegister`, `BadNumber`, `OutOfRange`, `UnknownName`, `DuplicateName`, `Misaligned`, `TooLong`, `UnknownDirective`, `BadString`. |
| `sim::Sim` | A simulator: `load(program)` resets and loads at 0, `set_state(&Machine)`, `step() -> Result<(), Fault>`, `state() -> Machine`, `read(addr) -> u8`, and `writes()`, every byte the last step wrote, with its address, in order. |
| `sim::Reference` | The reference simulator: `machine`, and `memory`, a `Memory`. `Reference::new()`. |
| `sim::Memory` | A `Bus`: a `BTreeMap<A, u8>`, every byte not in it zero. |
| `sim::Recording::new(&mut bus)` | A `Bus` that passes everything on, recording `reads` and `writes`. |
| `conformance::run_corpus(&mut dyn Sim)` | Every instruction with edge-case operands, a step each, on the simulator and on `Reference`. `Ok` with the cases run, or the first `Divergence`. |
| `conformance::run_program(&mut dyn Sim, program, max_steps)` | A program on both, compared after every step, until it halts, faults, or runs `max_steps`. `Ok` with the steps run. |
| `conformance::Divergence` | `case`, `insn` (its assembly), and `differences`, one `what: reference vs candidate` line each; `Display`. |

With an `osa` section, the crate also has the module `osa`: `WORD_BITS`,
`BIG_ENDIAN`, `REGISTERS` (each role and its register), `RECIPES`, and
`register(&machine, role)` and `set_register(&mut machine, role, value)`
to read and write a register by its role.

### The OSA compiler

`@onespec//onespec/osa` is the crate `onespec_osa`, the OSA compiler for
every ISA. It knows a target only through a `target::Target` made from
that ISA's `osa` module, here Iota's:

```rust
let target = Target {
    word_bits: iota::osa::WORD_BITS,
    big_endian: iota::osa::BIG_ENDIAN,
    registers: &iota::osa::REGISTERS,
    recipes: iota::osa::RECIPES,
};
```

| Item | What it is |
| --- | --- |
| `driver::Source { name, text }` | A source file; `name` is for errors. |
| `driver::compile(&sources, &symbols, &target, stack_top) -> Result<String, String>` | The sources, in order, as one program in assembly, for the ISA crate's `asm::assemble`. `symbols` is a `BTreeMap<String, u64>`; `stack_top` 0 is the top of memory. An error reads `name:line:column: message`. |
| `driver::interpret(&sources, &symbols, &target, stack_top, &size) -> Result<u64, String>` | What `main` returns, as OSA's interpreter runs it. `size` gives the bytes an assembly assembles to, so that globals are where the compiled program has them. |
| `driver::symbols(text)` | A symbols file, such as `board.s`, as a map. |
| `driver::value(expr, &symbols)` | An expression of numbers and symbols, such as `"RAM + RAM_SIZE"`. |
| `ARITH` | The source of `@onespec//onespec/osa:arith` (`mul`, `divu`, `modu`, `divmod`), to compile before a program that uses them. |

[`iota-isa/examples/run_osa.rs`](../iota-isa/examples/run_osa.rs)
compiles, assembles, and runs a program with them.

### The system crate

`:board` is the crate `board`; use it with the ISA's crate, for `Sim`.

| Item | What it is |
| --- | --- |
| `Devices` | A field per device, named as in `at(...)`, of its logic's type. A `Bus` over the address map: an address no device answers reads 0 and ignores writes. `tick()` ticks every device; `irq()` says whether any device asks for an interrupt. |
| `System` | `machine` and `devices`; `Default`. A `Sim`: `step` takes an interrupt if a device asks and the machine takes it, and otherwise runs one instruction, then ticks every device. |

### Device crates

`:console_contract` is the crate `console_contract`: `Word` (the
device's word type), `SIZE`, a `Word` constant per named offset
(`DATA`), and the trait `Console: Default` its logic implements:
`read(offset) -> u8`, `write(offset, value)`, `tick()` (by default
nothing), `irq() -> bool` with an interrupt line, and per port, `name()
-> uN` for an output or `set_name(value)` for an input. Call them with
the trait in scope: `use console_contract::Console as _;`.

`:console_logic`, from a `simple_mmio_device`, is the crate
`console_logic`: the struct `Console`, with a public field per state
register (a `Word`) and per array (a `Vec`), implementing the trait.
