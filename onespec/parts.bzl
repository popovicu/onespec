"""Ready-made simple MMIO devices: specs to make device targets from.

    load("//onespec:defs.bzl", "onespec_simple_mmio_device")
    load("//onespec:parts.bzl", "ram")

    onespec_simple_mmio_device(name = "ram", spec = ram(0x8000))

`name` names the generated crates and types; two parts of the same kind
with different specs (say, two sizes of RAM) in one system need different
names.
"""

load(":spec.bzl", "array", "port", "reg", "simple_mmio_device")

def _offset_bits(size):
    """The narrowest device word that holds every offset below `size`."""
    for bits in [8, 16, 32]:
        if size <= 1 << bits:
            return bits
    return 64

def ram(size, *, name = "ram"):
    """Read-write memory.

    Args:
      size: bytes.
      name: identifier for the part.

    Returns:
      A device struct.
    """
    return simple_mmio_device(
        name,
        size = size,
        word_bits = _offset_bits(size),
        state = [array("bytes", 8, size)],
        read = "value <- bytes[offset]",
        write = "bytes[offset] <- value",
        doc = "%d bytes of memory." % size,
    )

def console(*, name = "console", size = 1):
    """Test output: a program writes its text to DATA, its first byte, and
    tests check the bytes written there (`expect_writes`). It keeps nothing,
    and reads 0.

    Args:
      name: identifier for the part.
      size: bytes it answers; more than 1 absorbs the rest of a word stored
        at DATA, so that it lands nowhere else.

    Returns:
      A device struct.
    """
    return simple_mmio_device(
        name,
        size = size,
        word_bits = _offset_bits(size),
        consts = {"DATA": 0},
        doc = "Test output: tests check the bytes written to DATA.",
    )

def timer(*, name = "timer", bits = 32):
    """A counter of instructions, COUNT, which every instruction adds 1 to.

    COUNT is `bits` wide, its bytes least significant first; writing any
    of them sets it to 0.

    Args:
      name: identifier for the part.
      bits: width of the counter: 8, 16, 32, or 64.

    Returns:
      A device struct.
    """
    return simple_mmio_device(
        name,
        size = bits // 8,
        word_bits = bits,
        consts = {"COUNT": 0},
        state = [reg("count")],
        read = "value <- (count >>u (offset << 3)) & 0xff",
        write = "count <- 0",
        tick = "count <- count + 1",
        doc = "Counts instructions at COUNT; a write sets it to 0.",
    )

def ticker(period, *, name = "ticker"):
    """Asks for an interrupt every `period` instructions, until acknowledged.

    It keeps time on its own: it asks once each `period` instructions,
    however soon or late a request is acknowledged. Its one byte, PENDING,
    reads 1 while it asks and 0 otherwise; writing it acknowledges, and the
    line stays low until the current period ends.

    Args:
      period: instructions between interrupts, at least 1.
      name: identifier for the part.

    Returns:
      A device struct.
    """
    return simple_mmio_device(
        name,
        size = 1,
        word_bits = 32,
        consts = {"PENDING": 0},
        state = [reg("count"), reg("pending")],
        read = "value <- pending",
        write = "pending <- 0",
        tick = "if count == %d { count <- 0; pending <- 1 } else { count <- count + 1 }" % (period - 1),
        irq = "pending",
        doc = "Asks for an interrupt every %d instructions; PENDING reads whether it asks, and a write to it acknowledges." % period,
    )

def gpio(*, name = "gpio"):
    """Eight output pins, driven by writing OUT, and eight input pins, read at IN.

    Args:
      name: identifier for the part.

    Returns:
      A device struct.
    """
    return simple_mmio_device(
        name,
        size = 2,
        word_bits = 8,
        consts = {"IN": 1, "OUT": 0},
        state = [reg("out")],
        ports = [port("outputs", 8), port("inputs", 8, input = True)],
        read = "value <- (offset == OUT) ? out : (offset == IN) ? inputs : 0",
        write = "if offset == OUT { out <- value; outputs <- value }",
        doc = "Eight output pins at OUT, eight input pins at IN.",
    )
