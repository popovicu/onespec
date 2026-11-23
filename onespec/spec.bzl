"""Constructors for an ISA spec.

An ISA is plain Starlark data built from these functions. They only shape
the data; they do not validate it. All validation happens in one place,
the OneSpec tool, when the spec is checked.
"""

def regfile(name, *, count, width, aliases = [], constants = {}, doc = ""):
    """A register file: `count` registers of `width` bits.

    Args:
      name: identifier for the file, e.g. "x".
      count: number of registers, indexed 0..count-1.
      width: bits per register.
      aliases: optional assembly names, one per register in index order.
      constants: {index: value} for registers that always read `value`
        and ignore writes.
      doc: free-form description.

    Returns:
      A register file struct.
    """
    return struct(
        name = name,
        count = count,
        width = width,
        aliases = aliases,
        constants = [struct(index = i, value = v) for i, v in constants.items()],
        doc = doc,
    )

def field(name, width, *, fixed = False, regfile = None, signed = False):
    """One bit field of an instruction format.

    A field is exactly one of:
      - fixed: its value identifies the instruction (opcode-like);
      - a register operand: `regfile` names the file it indexes;
      - an immediate operand: neither of the above. `signed` immediates
        are sign-extended when read.

    Args:
      name: identifier for the field.
      width: bits.
      fixed: whether the field is part of the instruction's encoding.
      regfile: the register file struct a register operand indexes.
      signed: whether an immediate is sign-extended.

    Returns:
      A field struct.
    """
    return struct(
        name = name,
        width = width,
        fixed = fixed,
        regfile = regfile.name if regfile else None,
        signed = signed,
    )

def fmt(name, fields, *, doc = ""):
    """An instruction format: fields listed from most to least significant.

    Args:
      name: identifier for the format.
      fields: list of `field(...)` structs, MSB first.
      doc: free-form description.

    Returns:
      A format struct.
    """
    return struct(name = name, fields = fields, doc = doc)

def insn(name, format, encoding, semantics, *, custom_asm = None, doc = ""):
    """One instruction.

    Args:
      name: the mnemonic.
      format: the `fmt(...)` struct this instruction uses.
      encoding: {fixed field name: value} for every fixed field.
      semantics: what the instruction does, in the semantics language.
      custom_asm: assembly template with `{field}` placeholders, used for
        both assembling and disassembling. Without one, the template is the
        mnemonic followed by the operand fields in format order.
      doc: free-form description.

    Returns:
      An instruction struct.
    """
    return struct(
        name = name,
        format = format.name,
        encoding = encoding,
        semantics = semantics,
        custom_asm = custom_asm,
        doc = doc,
    )

def isa(name, *, insn_bits, word_bits, address_bits, endian, regfiles, formats, insns, state = [], interrupt = None, osa = None, doc = ""):
    """A complete ISA.

    Args:
      name: identifier for the ISA.
      insn_bits: width of every instruction.
      word_bits: width of the data word.
      address_bits: width of addresses and of the program counter.
      endian: "little" or "big".
      regfiles: list of `regfile(...)` structs.
      formats: list of `fmt(...)` structs.
      insns: list of `insn(...)` structs.
      state: `reg(...)` structs: registers outside the register files,
        which semantics name directly, such as an interrupt enable.
      interrupt: an `interrupt(...)` struct, for ISAs that take interrupts.
      osa: an `osa_target(...)` struct, for ISAs OSA compiles for.
      doc: free-form description.

    Returns:
      An ISA struct, ready to pass to `onespec(...)`.
    """
    return struct(
        name = name,
        insn_bits = insn_bits,
        word_bits = word_bits,
        address_bits = address_bits,
        endian = endian,
        regfiles = regfiles,
        formats = formats,
        insns = insns,
        state = state,
        interrupt = interrupt,
        osa = osa,
        doc = doc,
    )

def interrupt(*, when, then):
    """How an ISA takes an interrupt.

    Before each instruction, if a device's interrupt line is high and
    `when` holds, `then` runs, and the instruction that follows is the one
    at the `pc` it sets. Both see `pc` (the address of the instruction that
    would have run) and the ISA's state registers; neither sees operands
    or memory.

    Args:
      when: an expression: whether interrupts are taken, e.g. "ie".
      then: semantics, which assign `pc`: e.g. "epc <- pc; ie <- 0; pc <- 0x2".

    Returns:
      An interrupt struct, for `isa(interrupt = ...)`.
    """
    return struct(when = when, then = then)

def osa_target(*, sp, link, a, b, t, u, recipes):
    """How OSA, OneSpec's small language, compiles for an ISA.

    Registers are named as in assembly. Recipes are assembly in which
    `{a}`, `{b}`, `{t}`, `{u}` stand for those registers, `{k}` for a
    constant, and `{label}` for a label; see `onespec/osa/src/target.rs` for
    every recipe and what it must do.

    Args:
      sp: the stack pointer.
      link: where `call` leaves the return address.
      a: the first operand, and every result.
      b: the second operand.
      t: a temporary recipes may change.
      u: another temporary.
      recipes: {operation: assembly}.

    Returns:
      An OSA target struct, for `isa(osa = ...)`.
    """
    return struct(sp = sp, link = link, a = a, b = b, t = t, u = u, recipes = recipes)

def reg(name, *, reset = 0):
    """A named register: one word of a simple MMIO device's or an ISA's state.

    Args:
      name: identifier.
      reset: value after reset.

    Returns:
      A state struct.
    """
    return struct(name = name, kind = "reg", bits = None, count = None, reset = reset)

def array(name, bits, count):
    """An array of a simple MMIO device: `count` elements of `bits` bits, all zero after reset.

    Args:
      name: identifier.
      bits: width of each element.
      count: number of elements.

    Returns:
      A state struct.
    """
    return struct(name = name, kind = "array", bits = bits, count = count, reset = 0)

def port(name, bits, *, input = False):
    """A device's connection to the outside world: a value of `bits`.

    An output port is assigned by the device's semantics and holds its last
    value (pins); an input port is read by them.

    Args:
      name: identifier.
      bits: width.
      input: whether the device reads it rather than drives it.

    Returns:
      A port struct.
    """
    return struct(name = name, bits = bits, input = input)

def mmio_contract(name, *, size, word_bits = 32, consts = {}, ports = [], irq = False, doc = ""):
    """What the bus and programs see of a memory-mapped device.

    A contract has no behaviour of its own. A device gets its logic either
    from its spec (`simple_mmio_device`) or from a library written against
    the contract's generated crate (`onespec_mmio_device`).

    Args:
      name: identifier; also names the generated crates and types.
      size: bytes of address space the device answers.
      word_bits: width of the device's values.
      consts: {name: offset}: named offsets within the device. Programs see
        them too, as the addresses `<INSTANCE>_<NAME>`.
      ports: `port(...)` structs.
      irq: whether the device has an interrupt line, which asks the core
        for an interrupt while it is high.
      doc: free-form description.

    Returns:
      A contract struct.
    """
    return struct(name = name, size = size, word_bits = word_bits, consts = consts, ports = ports, irq = irq, doc = doc)

def simple_mmio_device(name, *, size, word_bits = 32, consts = {}, state = [], ports = [], read = "value <- 0", write = "", tick = "", irq = "", doc = ""):
    """A simple memory-mapped device: its whole behaviour is in its spec.

    It answers bus accesses to `size` bytes of addresses. Its `read` and
    `write` semantics run on every byte the bus reads or writes. They see `offset` (the byte's address within the device),
    `value` (the byte: assigned by `read`, given to `write`), the device's
    constants, state, and ports. Its `tick` semantics, if any, run once per
    instruction, after it, and see the constants, state, and ports.

    Args:
      name: identifier; also the name of the generated type.
      size: bytes of address space.
      word_bits: width of the device's values and registers.
      consts: {name: offset}: named offsets within the device. Programs see
        them too, as the addresses `<INSTANCE>_<NAME>`.
      state: `reg(...)` and `array(...)` structs.
      ports: `port(...)` structs.
      read: semantics of a byte read; assigns `value`.
      write: semantics of a byte write.
      tick: semantics of an instruction's passing, e.g. a counter's step.
      irq: an expression over the constants, state, and ports: the device's
        interrupt line, high while it is not 0. Empty for no line.
      doc: free-form description.

    Returns:
      A device struct.
    """
    return struct(
        name = name,
        size = size,
        word_bits = word_bits,
        consts = consts,
        state = state,
        ports = ports,
        read = read,
        write = write,
        tick = tick,
        irq = irq,
        doc = doc,
    )

def at(base, name, device):
    """Places a device in a system.

    Args:
      base: the address of the device's first byte.
      name: identifier for this instance, e.g. "console".
      device: label of the device target, e.g. ":console".

    Returns:
      An instance struct.
    """
    return struct(base = base, name = name, device = device)

def system(name, *, devices, doc = ""):
    """A system: devices on an ISA's bus, at their addresses.

    Args:
      name: identifier.
      devices: `at(...)` structs.
      doc: free-form description.

    Returns:
      A system struct, ready to pass to `onespec_system(...)`.
    """
    return struct(name = name, devices = devices, doc = doc)
