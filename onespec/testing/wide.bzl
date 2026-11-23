"""`wide`: a test ISA built to exercise everything `tiny` does not.

32-bit and big-endian, two register files (one with a constant register
that is not index 0, one with fewer registers than its fields can name),
a format whose fixed fields are split around the operands, a format with
no operands, odd-width signed and unsigned immediates, two memory widths,
a memory-to-memory move, two instructions sharing a mnemonic, relative
branches and an absolute jump, local bindings, state registers (one
with a reset value that is not 0), and interrupts. It also has what a
compiler needs (arithmetic, logic, shifts, comparisons, word and byte
memory, calls), so OSA is tested on it too.
"""

load("//onespec:defs.bzl", "field", "fmt", "insn", "interrupt", "isa", "osa_target", "reg", "regfile")

X = regfile("x", count = 16, width = 32, constants = {15: 0xFFFFFFFF})
F = regfile("f", count = 3, width = 32, aliases = ["fa", "fb", "fc"])

R = fmt("R", [
    field("op", 6, fixed = True),
    field("rd", 4, regfile = X),
    field("rs1", 4, regfile = X),
    field("rs2", 4, regfile = X),
    field("fn", 8, fixed = True),
    field("sub", 6, fixed = True),
])

FX = fmt("FX", [
    field("op", 6, fixed = True),
    field("fd", 2, regfile = F),
    field("fs", 2, regfile = F),
    field("xs", 4, regfile = X),
    field("imm", 18, signed = True),
])

M = fmt("M", [
    field("op", 6, fixed = True),
    field("rd", 4, regfile = X),
    field("rs1", 4, regfile = X),
    field("off", 12, signed = True),
    field("k", 6),
])

S = fmt("S", [
    field("op", 6, fixed = True),
    field("rs2", 4, regfile = X),
    field("rs1", 4, regfile = X),
    field("off", 18, signed = True),
])

B = fmt("B", [
    field("op", 6, fixed = True),
    field("rs1", 4, regfile = X),
    field("rs2", 4, regfile = X),
    field("off", 18, signed = True),
])

N = fmt("N", [field("op", 32, fixed = True)])

U = fmt("U", [
    field("op", 6, fixed = True),
    field("rd", 4, regfile = X),
    field("imm", 22),
])

JL = fmt("JL", [
    field("op", 6, fixed = True),
    field("rd", 4, regfile = X),
    field("off", 22, signed = True),
])

JA = fmt("JA", [
    field("op", 6, fixed = True),
    field("target", 26),
])

# x15 always reads all ones, so `add {t}, x15, 2` sets t to 1.
_CONST = "lui {a}, {k} >> 10\nadd {a}, {a}, {k} & 0x3ff"

OSA = osa_target(
    sp = "x14",
    link = "x13",
    a = "x1",
    b = "x2",
    t = "x3",
    u = "x4",
    recipes = {
        "add": "add {a}, {a}, {b}",
        "add_k_s18": "add {a}, {a}, {k}",
        "adjust_sp": "lui {t}, {k} >> 10\nadd {t}, {t}, {k} & 0x3ff\nadd x14, x14, {t}",
        "adjust_sp_s18": "add x14, x14, {k}",
        "and": "and {a}, {a}, {b}",
        "branch_zero": "add {t}, x15, 2\nsltu {t}, {a}, {t}\nadd {u}, x15, 1\nblt {u}, {t}, {label}",
        "call": "jal x13, {label}",
        "const": _CONST,
        "const_s17": "add {a}, x15, {k} + 1",
        "eq": "xor {a}, {a}, {b}\nadd {t}, x15, 2\nsltu {a}, {a}, {t}",
        "frame": _CONST + "\nadd {a}, {a}, x14",
        "frame_s18": "add {a}, x14, {k}",
        "halt": "jmp {label}",
        "jump": "jmp {label}",
        "load32": "lw {a}, 0({a})",
        "load_frame_s18": "lw {a}, {k}(x14)",
        "load8": "lbk {a}, 0({a}), 0",
        "lts": "slt {a}, {a}, {b}",
        "ltu": "sltu {a}, {a}, {b}",
        "move": "add {b}, {a}, 0",
        "or": "or {a}, {a}, {b}",
        "pop": "lw {a}, 0(x14)\nadd x14, x14, 4",
        "push": "add x14, x14, -4\nsw {a}, 0(x14)",
        "return": "jalr x15, 0(x13), 0",
        "shl": "sll {a}, {a}, {b}",
        "shrs": "sra {a}, {a}, {b}",
        "shru": "srl {a}, {a}, {b}",
        "store32": "sw {b}, 0({a})",
        "store_frame_s18": "sw {a}, {k}(x14)",
        "store8": "sb {b}, 0({a})",
        "sub": "sub {a}, {a}, {b}",
        "xor": "xor {a}, {a}, {b}",
        # The interrupt's entry follows jmp, at 0x4.
        "interrupt_start": "jmp {label}",
        "interrupt_enter": "add x14, x14, -20\nsw {a}, 0(x14)\nsw {b}, 4(x14)\nsw {t}, 8(x14)\nsw {u}, 12(x14)\nsw x13, 16(x14)",
        "interrupt_exit": "lw x13, 16(x14)\nlw {u}, 12(x14)\nlw {t}, 8(x14)\nlw {b}, 4(x14)\nlw {a}, 0(x14)\nadd x14, x14, 20\nreti",
        # mark <- mark | 1: u is 1, as x15 is all ones.
        "interrupts_on": "getm {t}, 0\nadd {u}, x15, 2\nor {t}, {t}, {u}\nsetm {t}, 0",
    },
)

def _alu(name, sub, expr):
    return insn(name, R, {"op": 0, "fn": 1, "sub": sub}, "rd <- %s; pc <- pc + 4" % expr)

WIDE = isa(
    "wide",
    insn_bits = 32,
    word_bits = 32,
    address_bits = 32,
    endian = "big",
    regfiles = [X, F],
    formats = [R, FX, M, S, B, N, U, JL, JA],
    insns = [
        insn("add", R, {"op": 0, "fn": 1, "sub": 0}, "rd <- rs1 + rs2; pc <- pc + 4"),
        insn("sltu", R, {"op": 0, "fn": 1, "sub": 1}, "rd <- (rs1 <u rs2) ? 1 : 0; pc <- pc + 4"),
        insn("fadd", FX, {"op": 1}, "fd <- fs + xs + imm; pc <- pc + 4"),
        insn(
            "lbk",
            M,
            {"op": 2},
            "rd <- mem8[rs1 + off] << k; pc <- pc + 4",
            custom_asm = "lbk {rd}, {off}({rs1}), {k}",
        ),
        insn(
            "jalr",
            M,
            {"op": 3},
            "let t = rs1 + off; rd <- pc + k; pc <- t",
            custom_asm = "jalr {rd}, {off}({rs1}), {k}",
        ),
        insn("sw", S, {"op": 4}, "mem32[rs1 + off] <- rs2; pc <- pc + 4", custom_asm = "sw {rs2}, {off}({rs1})"),
        insn("blt", B, {"op": 5}, "if rs1 <s rs2 { pc <- pc + off } else { pc <- pc + 4 }"),
        insn("nop", N, {"op": 0xFFFFFFFF}, "pc <- pc + 4", doc = "Does nothing.\n\nDocs may span lines."),
        insn(
            "mmv",
            S,
            {"op": 6},
            "mem8[rs1 + off] <- mem8[rs2]; pc <- pc + 4",
            custom_asm = "mmv {off}({rs1}), ({rs2})",
        ),
        # Shares its mnemonic with `add`; the operands tell them apart.
        insn("addi", S, {"op": 7}, "rs2 <- rs1 + off; pc <- pc + 4", custom_asm = "add {rs2}, {rs1}, {off}"),
        # An absolute jump: `target` is a word address.
        insn("jmp", JA, {"op": 8}, "pc <- target << 2"),
        # What a compiler needs besides the above.
        _alu("sub", 2, "rs1 - rs2"),
        _alu("and", 3, "rs1 & rs2"),
        _alu("or", 4, "rs1 | rs2"),
        _alu("xor", 5, "rs1 ^ rs2"),
        _alu("sll", 6, "rs1 << rs2"),
        _alu("srl", 7, "rs1 >>u rs2"),
        _alu("sra", 8, "rs1 >>s rs2"),
        _alu("slt", 9, "(rs1 <s rs2) ? 1 : 0"),
        insn("lw", S, {"op": 9}, "rs2 <- mem32[rs1 + off]; pc <- pc + 4", custom_asm = "lw {rs2}, {off}({rs1})"),
        insn("sb", S, {"op": 10}, "mem8[rs1 + off] <- rs2; pc <- pc + 4", custom_asm = "sb {rs2}, {off}({rs1})"),
        insn("jal", JL, {"op": 11}, "rd <- pc + 4; pc <- pc + off"),
        insn("lui", U, {"op": 12}, "rd <- imm << 10; pc <- pc + 4"),
        # The state register, written and read.
        insn("setm", U, {"op": 13}, "mark <- rd ^ imm; pc <- pc + 4"),
        insn("getm", U, {"op": 14}, "rd <- mark + imm; pc <- pc + 4"),
        insn("reti", N, {"op": 0xFFFFFFFE}, "pc <- epc; mark <- mark | 1", doc = "Returns from an interrupt."),
    ],
    state = [reg("mark", reset = 0x5A), reg("epc")],
    # Bit 0 of mark enables interrupts; the handler is at 0x4.
    interrupt = interrupt(when = "mark & 1", then = "let back = pc; epc <- back; mark <- mark ^ 1; pc <- 0x4"),
    osa = OSA,
)
