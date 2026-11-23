"""Unit tests for the spec constructors."""

load("@bazel_skylib//lib:unittest.bzl", "asserts", "unittest")
load(":spec.bzl", "array", "at", "field", "fmt", "insn", "isa", "mmio_contract", "port", "reg", "regfile", "simple_mmio_device", "system")

_R = regfile("r", count = 4, width = 8, constants = {0: 0, 3: 255})

def _field_test(ctx):
    env = unittest.begin(ctx)
    op = field("op", 4, fixed = True)
    rd = field("rd", 2, regfile = _R)
    imm = field("imm", 6, signed = True)
    asserts.equals(env, (True, None, False), (op.fixed, op.regfile, op.signed))
    asserts.equals(env, (False, "r", False), (rd.fixed, rd.regfile, rd.signed))
    asserts.equals(env, (False, None, True), (imm.fixed, imm.regfile, imm.signed))
    return unittest.end(env)

field_test = unittest.make(_field_test)

def _regfile_constants_test(ctx):
    env = unittest.begin(ctx)
    asserts.equals(env, [(0, 0), (3, 255)], [(c.index, c.value) for c in _R.constants])
    return unittest.end(env)

regfile_constants_test = unittest.make(_regfile_constants_test)

def _insn_refers_to_format_by_name_test(ctx):
    env = unittest.begin(ctx)
    a = fmt("A", [field("op", 8, fixed = True)])
    i = insn("nop", a, {"op": 0}, "pc <- pc + 1")
    asserts.equals(env, "A", i.format)
    asserts.equals(env, None, i.custom_asm)
    return unittest.end(env)

insn_refers_to_format_by_name_test = unittest.make(_insn_refers_to_format_by_name_test)

def _isa_encodes_to_json_test(ctx):
    env = unittest.begin(ctx)
    a = fmt("A", [field("op", 8, fixed = True)])
    spec = isa(
        "t",
        insn_bits = 8,
        word_bits = 8,
        address_bits = 8,
        endian = "little",
        regfiles = [_R],
        formats = [a],
        insns = [insn("nop", a, {"op": 0}, "pc <- pc + 1")],
    )
    decoded = json.decode(json.encode(spec))
    asserts.equals(env, "nop", decoded["insns"][0]["name"])
    asserts.equals(env, {"op": 0}, decoded["insns"][0]["encoding"])
    asserts.equals(env, 255, decoded["regfiles"][0]["constants"][1]["value"])
    return unittest.end(env)

isa_encodes_to_json_test = unittest.make(_isa_encodes_to_json_test)

def _system_encodes_to_json_test(ctx):
    env = unittest.begin(ctx)
    console = simple_mmio_device(
        "console",
        size = 2,
        consts = {"DATA": 0},
        state = [reg("count", reset = 1), array("buf", 8, 4)],
        ports = [port("tx", 8)],
        write = "tx <- value",
    )
    decoded = json.decode(json.encode(system("s", devices = [at(0xFF00, "console", console)])))
    placed = decoded["devices"][0]
    asserts.equals(env, (0xFF00, "console"), (placed["base"], placed["name"]))
    asserts.equals(env, "value <- 0", placed["device"]["read"])
    asserts.equals(env, [("reg", None, 1), ("array", 8, 0)], [(x["kind"], x["bits"], x["reset"]) for x in placed["device"]["state"]])
    asserts.equals(env, (False, 8), (placed["device"]["ports"][0]["input"], placed["device"]["ports"][0]["bits"]))
    return unittest.end(env)

system_encodes_to_json_test = unittest.make(_system_encodes_to_json_test)

def _contract_encodes_to_json_test(ctx):
    env = unittest.begin(ctx)
    contract = mmio_contract("uart", size = 8, word_bits = 8, consts = {"DATA": 0}, ports = [port("tx", 8)])
    decoded = json.decode(json.encode(contract))
    asserts.equals(env, ("uart", 8, 8, {"DATA": 0}), (decoded["name"], decoded["size"], decoded["word_bits"], decoded["consts"]))
    asserts.equals(env, "tx", decoded["ports"][0]["name"])
    return unittest.end(env)

contract_encodes_to_json_test = unittest.make(_contract_encodes_to_json_test)

def spec_test_suite(name):
    unittest.suite(
        name,
        field_test,
        regfile_constants_test,
        insn_refers_to_format_by_name_test,
        isa_encodes_to_json_test,
        system_encodes_to_json_test,
        contract_encodes_to_json_test,
    )
