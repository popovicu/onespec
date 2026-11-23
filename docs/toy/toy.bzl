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
