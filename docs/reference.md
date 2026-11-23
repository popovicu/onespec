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

