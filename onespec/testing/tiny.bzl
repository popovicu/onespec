"""`tiny`: the smallest useful ISA. Shared by framework tests.

One 8-bit format, five instructions, four registers. Words are 16 bits
but addresses only 8, so values are narrowed to reach memory, and loads
read two bytes, little-endian. `pick` and `keep` test words as conditions:
a word narrower than 32 bits must wrap before it is tested.
"""

load("//onespec:defs.bzl", "field", "fmt", "insn", "isa", "regfile")

R = regfile("r", count = 4, width = 16)

A = fmt("A", [
    field("op", 4, fixed = True),
    field("rd", 2, regfile = R),
    field("rs", 2, regfile = R),
])

TINY = isa(
    "tiny",
    insn_bits = 8,
    word_bits = 16,
    address_bits = 8,
    endian = "little",
    regfiles = [R],
    formats = [A],
    insns = [
        insn("mov", A, {"op": 0}, "rd <- rs; pc <- pc + 1"),
        insn("add", A, {"op": 1}, "rd <- rd + rs; pc <- pc + 1"),
        insn("ld", A, {"op": 2}, "rd <- mem16[rs]; pc <- pc + 1"),
        # 0xffff + 1 wraps to 0, so rd stays.
        insn("pick", A, {"op": 3}, "rd <- (rd + rs) ? rs : rd; pc <- pc + 1"),
        # ~0xffff is 0, so rd stays.
        insn("keep", A, {"op": 4}, "if ~rd { rd <- rs }; pc <- pc + 1"),
    ],
)
