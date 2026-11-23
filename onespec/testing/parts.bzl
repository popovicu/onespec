"""Devices shared by framework tests, the way `tiny` and `wide` are shared.

`PINS` uses every feature of a simple device: an array, registers with a
reset value, constants, an input port, and a level output. `UART` is a
contract whose logic is written by hand. The rest of the tests use
OneSpec's own parts (`//onespec:parts.bzl`).
"""

load("//onespec:defs.bzl", "array", "mmio_contract", "port", "reg", "simple_mmio_device")

# OUT drives the `leds`; IN reads the `buttons`; COUNT counts writes to OUT;
# LOG keeps the exclusive-or of everything written to it.
PINS = simple_mmio_device(
    "pins",
    size = 4,
    word_bits = 16,
    consts = {"COUNT": 2, "IN": 1, "LOG": 3, "OUT": 0},
    state = [reg("out"), reg("count", reset = 0x100), array("log", 8, 1)],
    ports = [port("leds", 8), port("buttons", 8, input = True)],
    read = "value <- (offset == OUT) ? out : (offset == IN) ? buttons : (offset == COUNT) ? count & 0xFF : 0",
    write = "if offset == OUT { out <- value; leds <- value; count <- count + 1 } else if offset == LOG { log[0] <- log[0] ^ value }",
)

# Reads 0x42 and ignores writes: a device with no write semantics, and an
# output port named like the wires a system's hardware uses.
IDENT = simple_mmio_device(
    "ident",
    size = 1,
    word_bits = 8,
    ports = [port("sel", 8)],
    read = "value <- 0x42",
)

# A contract whose logic is written by hand: STATUS reads how many bytes
# were written to DATA, which `count` shows too; DATA reads the `rx` input.
UART = mmio_contract(
    "uart",
    size = 2,
    word_bits = 8,
    consts = {"DATA": 0, "STATUS": 1},
    ports = [port("rx", 8, input = True), port("count", 8)],
)
