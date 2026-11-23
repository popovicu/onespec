"""Iota: a tiny 16-bit ISA. This file is the whole specification."""

load("//onespec:defs.bzl", "field", "fmt", "insn", "isa", "osa_target", "regfile")

X = regfile(
    "x",
    count = 8,
    width = 16,
    constants = {0: 0},
    aliases = ["zero", "ra", "sp", "a0", "a1", "a2", "t0", "t1"],
    doc = "General-purpose registers. x0 always reads zero.",
)

# The opcode is always bits [15:12] and rs1 is always bits [8:6].

R = fmt("R", [
    field("op", 4, fixed = True),
    field("rd", 3, regfile = X),
    field("rs1", 3, regfile = X),
    field("rs2", 3, regfile = X),
    field("fn", 3, fixed = True),
], doc = "Register-register operations. `fn` selects the operation.")

I = fmt("I", [
    field("op", 4, fixed = True),
    field("rd", 3, regfile = X),
    field("rs1", 3, regfile = X),
    field("imm", 6, signed = True),
], doc = "Register and a small signed immediate.")

S = fmt("S", [
    field("op", 4, fixed = True),
    field("rs2", 3, regfile = X),
    field("rs1", 3, regfile = X),
    field("imm", 6, signed = True),
], doc = "Stores: `rs2` is written to memory at `rs1 + imm`.")

B = fmt("B", [
    field("op", 4, fixed = True),
    field("rs1", 3, regfile = X),
    field("off", 9, signed = True),
], doc = "Branches on `rs1`. `off` counts instructions from this one.")

J = fmt("J", [
    field("op", 4, fixed = True),
    field("rd", 3, regfile = X),
    field("off", 9, signed = True),
], doc = "Jumps. `off` counts instructions from this one.")

U = fmt("U", [
    field("op", 4, fixed = True),
    field("r", 3, regfile = X),
    field("imm", 9, signed = True),
], doc = "Constant loads. `r` may be both read and written.")

def _seq(semantics):
    """Semantics of an instruction that falls through to the next one."""
    return semantics + "; pc <- pc + 2"

def _alu(name, fn, expr, doc):
    return insn(name, R, {"op": 0x0, "fn": fn}, _seq("rd <- " + expr), doc = doc)

def _cmp(name, fn, op, doc):
    return insn(name, R, {"op": 0x1, "fn": fn}, _seq("rd <- (rs1 %s rs2) ? 1 : 0" % op), doc = doc)

def _branch(name, op, cond, doc):
    return insn(name, B, {"op": op}, "if %s { pc <- pc + (off << 1) } else { pc <- pc + 2 }" % cond, doc = doc)

# How OSA compiles for Iota. Any constant takes `ldi` then `ldh`.
_CONST = "ldi {a}, {k} & 0xff\nldh {a}, {k} >> 8"

# Iota's shifts use the low 4 bits of the amount; OSA's shift by 16 or more
# gives 0 (or, for >>s, copies of the sign bit). t becomes all ones if the
# amount is below 16, else 0, and masks the result.
_FAR = "ldi {t}, {label} & 0xff\nldh {t}, {label} >> 8\njalr zero, {t}, 0"

_BELOW_16 = "ldi {t}, 16\nsltu {t}, {b}, {t}\nsub {t}, zero, {t}\n"

OSA = osa_target(
    sp = "sp",
    link = "ra",
    a = "a0",
    b = "a1",
    t = "t0",
    u = "t1",
    recipes = {
        "add": "add {a}, {a}, {b}",
        "add_k_s6": "addi {a}, {a}, {k}",
        "adjust_sp": "ldi {t}, {k} & 0xff\nldh {t}, {k} >> 8\nadd sp, sp, {t}",
        "adjust_sp_s6": "addi sp, sp, {k}",
        "and": "and {a}, {a}, {b}",
        "and_k_s6": "andi {a}, {a}, {k}",
        # Iota's branches and jal reach 256 instructions, which a function
        # outgrows quickly: jumps and calls load the address, unless near.
        "branch_zero": "bnz {a}, 4\n" + _FAR,
        "branch_zero_s9": "bz {a}, {label}",
        "call": "ldi {t}, {label} & 0xff\nldh {t}, {label} >> 8\njalr ra, {t}, 0",
        "call_s9": "jal ra, {label}",
        "const": _CONST,
        "const_s9": "ldi {a}, {k}",
        "eq": "xor {a}, {a}, {b}\nldi {t}, 1\nsltu {a}, {a}, {t}",
        "frame": _CONST + "\nadd {a}, {a}, sp",
        "frame_s6": "addi {a}, sp, {k}",
        "halt": "jal zero, {label}",
        "jump": _FAR,
        "jump_s9": "jal zero, {label}",
        "load16": "lw {a}, 0({a})",
        "load_frame_s6": "lw {a}, {k}(sp)",
        "load8": "lbu {a}, 0({a})",
        "lts": "slt {a}, {a}, {b}",
        "ltu": "sltu {a}, {a}, {b}",
        "move": "add {b}, {a}, zero",
        "or": "or {a}, {a}, {b}",
        "pop": "lw {a}, 0(sp)\naddi sp, sp, 2",
        "push": "addi sp, sp, -2\nsw {a}, 0(sp)",
        "return": "jalr zero, ra, 0",
        "shl": _BELOW_16 + "sll {a}, {a}, {b}\nand {a}, {a}, {t}",
        # A shift by a constant, always below 16, needs no mask.
        "shl_k": "ldi {t}, {k}\nsll {a}, {a}, {t}",
        # a >>s b where t is set, else u, the sign copied everywhere.
        "shrs": _BELOW_16 + "ldi {u}, 15\nsra {u}, {a}, {u}\nsra {a}, {a}, {b}\n" +
                "xor {a}, {a}, {u}\nand {a}, {a}, {t}\nxor {a}, {a}, {u}",
        "shrs_k": "ldi {t}, {k}\nsra {a}, {a}, {t}",
        "shru": _BELOW_16 + "srl {a}, {a}, {b}\nand {a}, {a}, {t}",
        "shru_k": "ldi {t}, {k}\nsrl {a}, {a}, {t}",
        "store16": "sw {b}, 0({a})",
        "store_frame_s6": "sw {a}, {k}(sp)",
        "store8": "sb {b}, 0({a})",
        "sub": "sub {a}, {a}, {b}",
        "xor": "xor {a}, {a}, {b}",
    },
)

IOTA = isa(
    "iota",
    insn_bits = 16,
    word_bits = 16,
    address_bits = 16,
    endian = "little",
    regfiles = [X],
    formats = [R, I, S, B, J, U],
    insns = [
        _alu("add", 0, "rs1 + rs2", "Add."),
        _alu("sub", 1, "rs1 - rs2", "Subtract."),
        _alu("and", 2, "rs1 & rs2", "Bitwise and."),
        _alu("or", 3, "rs1 | rs2", "Bitwise or."),
        _alu("xor", 4, "rs1 ^ rs2", "Bitwise exclusive or."),
        _alu("sll", 5, "rs1 << (rs2 & 15)", "Shift left."),
        _alu("srl", 6, "rs1 >>u (rs2 & 15)", "Shift right, filling with zeros."),
        _alu("sra", 7, "rs1 >>s (rs2 & 15)", "Shift right, copying the sign bit."),
        _cmp("slt", 0, "<s", "1 if rs1 < rs2 as signed numbers, else 0."),
        _cmp("sltu", 1, "<u", "1 if rs1 < rs2 as unsigned numbers, else 0."),
        insn("addi", I, {"op": 0x2}, _seq("rd <- rs1 + imm"), doc = "Add a small constant."),
        insn("andi", I, {"op": 0x3}, _seq("rd <- rs1 & imm"), doc = "Mask with a small constant."),
        insn(
            "lw",
            I,
            {"op": 0x4},
            _seq("rd <- mem16[rs1 + imm]"),
            custom_asm = "lw {rd}, {imm}({rs1})",
            doc = "Load a word.",
        ),
        insn(
            "sw",
            S,
            {"op": 0x5},
            _seq("mem16[rs1 + imm] <- rs2"),
            custom_asm = "sw {rs2}, {imm}({rs1})",
            doc = "Store a word.",
        ),
        insn(
            "lbu",
            I,
            {"op": 0xD},
            _seq("rd <- mem8[rs1 + imm]"),
            custom_asm = "lbu {rd}, {imm}({rs1})",
            doc = "Load a byte, zero-extended.",
        ),
        insn(
            "sb",
            S,
            {"op": 0xC},
            _seq("mem8[rs1 + imm] <- rs2"),
            custom_asm = "sb {rs2}, {imm}({rs1})",
            doc = "Store the low byte of `rs2`.",
        ),
        insn("ldi", U, {"op": 0x6}, _seq("r <- imm"), doc = "Load a constant in -256..255."),
        insn(
            "ldh",
            U,
            {"op": 0x7},
            _seq("r <- ((imm & 0xFF) << 8) | (r & 0xFF)"),
            doc = "Replace the high byte. `ldi` then `ldh` loads any 16-bit constant.",
        ),
        _branch("bz", 0x8, "rs1 == 0", "Branch if zero."),
        _branch("bnz", 0x9, "rs1 != 0", "Branch if not zero."),
        insn(
            "jal",
            J,
            {"op": 0xA},
            "rd <- pc + 2; pc <- pc + (off << 1)",
            doc = "Jump and link: `rd` gets the return address.",
        ),
        insn(
            "jalr",
            I,
            {"op": 0xB},
            "rd <- pc + 2; pc <- rs1 + imm",
            doc = "Jump to a register plus offset and link.",
        ),
    ],
    osa = OSA,
    doc = "A tiny 16-bit RISC ISA. Opcodes 0xE-0xF are reserved.",
)
