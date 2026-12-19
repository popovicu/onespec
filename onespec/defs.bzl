"""Public API: the spec constructors and the `onespec` macros."""

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_common", "rust_library", "rust_shared_library", "rust_test")
load("@rules_shell//shell:sh_test.bzl", "sh_test")
load("//onespec/rtl:verilator.bzl", "verilator_binary", "verilator_lint_test")
load("//onespec/web:wasm.bzl", "wasm")
load(
    ":spec.bzl",
    _array = "array",
    _at = "at",
    _field = "field",
    _fmt = "fmt",
    _insn = "insn",
    _interrupt = "interrupt",
    _isa = "isa",
    _mmio_contract = "mmio_contract",
    _osa_target = "osa_target",
    _port = "port",
    _reg = "reg",
    _regfile = "regfile",
    _simple_mmio_device = "simple_mmio_device",
    _system = "system",
)

array = _array
at = _at
field = _field
fmt = _fmt
insn = _insn
interrupt = _interrupt
isa = _isa
mmio_contract = _mmio_contract
osa_target = _osa_target
port = _port
reg = _reg
regfile = _regfile
simple_mmio_device = _simple_mmio_device
system = _system

OneSpecIsaInfo = provider(
    doc = "Everything `onespec` generated for one ISA.",
    fields = {
        "name": "The ISA's name from its spec, which is also the name of its Rust crate.",
        "spec": "File: the checked spec, as JSON.",
        "doc": "File: the reference document, as Markdown.",
        "assembler": "FilesToRunProvider: `assembler <in.s> <out.bin>`, for build actions.",
        "simulator": "File: `simulator <program.bin> [--max-steps N] [--expect NAME=VALUE]...`, for tests.",
        "simulator_runfiles": "runfiles: what the simulator needs to run.",
        "rtl": "File: `rtl <program.bin> [max steps]`, the core in Verilator, printing a trace.",
        "sv": "File: the core in SystemVerilog, module `<isa>_core`.",
        "rtl_runfiles": "runfiles: what `rtl` needs to run.",
        "osa_compiler": "FilesToRunProvider: the OSA compiler, `osa_compiler [--symbols FILE] [--stack-top EXPR] " +
                        "[--interpret] <in.osa>... <out>`, for build actions; None without an `osa` section.",
    },
)

OneSpecSystemInfo = provider(
    doc = "Everything `onespec_system` generated for one system.",
    fields = {
        "name": "The system's name from its spec, which is also the name of its Rust crate.",
        "spec": "File: the checked system, as JSON, including its ISA.",
        "symbols": "File: the system's symbols, as assembly definitions.",
        "doc": "File: the reference document, as Markdown.",
        "isa": "The `OneSpecIsaInfo` of the system's ISA.",
        "simulator": "File: the system's simulator, which takes what the ISA's takes and `--expect-writes DEVICE.REGISTER=FILE`.",
        "simulator_runfiles": "runfiles: what the simulator needs to run.",
        "devices": "dict: each device instance's name to its `OneSpecMmioDeviceInfo`.",
    },
)

OneSpecMmioContractInfo = provider(
    doc = "An MMIO device's contract: what the bus and programs see of it.",
    fields = {
        "name": "The device's name from the contract.",
        "spec": "File: the checked contract, as JSON.",
        "sv_package": "File: the contract's constants as a SystemVerilog package, `<contract>_contract`.",
    },
)

OneSpecMmioDeviceInfo = provider(
    doc = "An MMIO device: its contract, and the logic that implements it.",
    fields = {
        "contract": "The `OneSpecMmioContractInfo` of the device's contract.",
        "contract_crate": "The name of the contract's Rust crate.",
        "contract_label": "The label of the contract's target, as text.",
        "logic_label": "The label of the logic's target, as text.",
        "logic_crate": "The name of the Rust crate with the device's logic.",
        "rtl": "list of File: the device in SystemVerilog, module `<contract>_device`, after its " +
               "contract's package; None if it has none yet.",
        "spec": "File: a simple device's checked spec, as JSON; None for hand-written logic.",
    },
)

def _isa_bundle_impl(ctx):
    crate = ctx.attr.crate
    return [
        OneSpecIsaInfo(
            name = ctx.attr.crate_name,
            spec = ctx.file.spec,
            doc = ctx.file.doc,
            assembler = ctx.attr.assembler[DefaultInfo].files_to_run,
            simulator = ctx.executable.simulator,
            simulator_runfiles = ctx.attr.simulator[DefaultInfo].default_runfiles,
            osa_compiler = ctx.attr.osa_compiler[DefaultInfo].files_to_run if ctx.attr.osa_compiler else None,
            rtl = ctx.executable.rtl,
            sv = ctx.file.sv,
            rtl_runfiles = ctx.attr.rtl[DefaultInfo].default_runfiles,
        ),
        DefaultInfo(files = depset([ctx.file.spec, ctx.file.doc])),
        # Forwarded, so that Rust targets can depend on the ISA directly.
        crate[rust_common.crate_info],
        crate[rust_common.dep_info],
    ]

# The target named after the ISA: one place to get everything from.
_isa_bundle = rule(
    implementation = _isa_bundle_impl,
    attrs = {
        "assembler": attr.label(mandatory = True, executable = True, cfg = "exec"),
        "crate": attr.label(mandatory = True, providers = [rust_common.crate_info]),
        "crate_name": attr.string(mandatory = True),
        "doc": attr.label(mandatory = True, allow_single_file = True),
        "osa_compiler": attr.label(executable = True, cfg = "exec"),
        # Run by tests on the machine running them, and never built for the
        # targets the crates are (wasm, for the playground).
        "rtl": attr.label(mandatory = True, executable = True, cfg = "exec"),
        "sv": attr.label(mandatory = True, allow_single_file = [".sv"]),
        "simulator": attr.label(mandatory = True, executable = True, cfg = "target"),
        "spec": attr.label(mandatory = True, allow_single_file = True),
    },
)

def _spec_json_impl(ctx):
    raw = ctx.actions.declare_file(ctx.attr.out + ".raw")
    ctx.actions.write(raw, ctx.attr.spec)
    out = ctx.actions.declare_file(ctx.attr.out)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [ctx.attr.check, raw.path, out.path],
        inputs = [raw],
        outputs = [out],
        mnemonic = "OneSpecCheck",
        progress_message = "Checking ISA spec %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_spec_json = rule(
    implementation = _spec_json_impl,
    attrs = {
        "check": attr.string(default = "check", doc = "The tool's command that checks this kind of spec."),
        "out": attr.string(mandatory = True),
        "spec": attr.string(mandatory = True),
        "_tool": attr.label(default = "//onespec/tool:onespec", executable = True, cfg = "exec"),
    },
)

def _gen_impl(ctx):
    out = ctx.actions.declare_file(ctx.attr.out)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [ctx.attr.generator, ctx.file.spec.path, out.path],
        inputs = [ctx.file.spec],
        outputs = [out],
        mnemonic = "OneSpecGen",
        progress_message = "Generating %{output}",
    )
    return [DefaultInfo(files = depset([out]))]

# Runs one generator of the OneSpec tool on a checked spec.
_gen = rule(
    implementation = _gen_impl,
    attrs = {
        "generator": attr.string(mandatory = True),
        "out": attr.string(mandatory = True),
        "spec": attr.label(mandatory = True, allow_single_file = [".json"]),
        "_tool": attr.label(default = "//onespec/tool:onespec", executable = True, cfg = "exec"),
    },
)

# Modules of the generated Rust crate; "lib" is the crate root.
_RUST_MODULES = ["lib", "insn", "machine", "execute", "disasm", "asm", "sim", "conformance"]

def onespec(name, spec, **kwargs):
    """Turns an ISA spec into build targets.

    Targets:
      <name>: the ISA. Provides `OneSpecIsaInfo` for the other `onespec_*`
        rules, and is a Rust crate with the generated modules, named after
        the spec (not the target), so Rust targets can depend on it. Building it builds the checked
        spec and the reference document.
      <name>_json: the checked spec as JSON (<name>.json). Building anything
        fails if the spec is invalid.
      <name>_md: the reference document (<name>.md).
      <name>_highlight: syntax highlighting data for the ISA's assembly
        (<name>_highlight.json).
      <name>_rs: the Rust crate itself; <name>_rs_<module> is the source of
        each module.
      <name>_asm: assembler, `<name>_asm <in.s> <out.bin>`.
      <name>_sim: simulator, `<name>_sim <program.bin> [--max-steps N]
        [--expect NAME=VALUE]...`. Runs until an instruction jumps to
        itself, then prints the state.
      <name>_corpus: writes the conformance corpus for a testbench, and
        prints what the reference ends each case with.
      <name>_rtl: the core in Verilator: `<name>_rtl program.bin` prints a
        trace; `<name>_rtl --corpus <cases>` runs the corpus.
      <name>_rtl_corpus_test: the corpus on the core and the reference,
        compared case by case: pc, registers, and memory.
      <name>_osa: with an `osa` section, the OSA compiler, `<name>_osa
        [--symbols FILE] [--stack-top EXPR] [--interpret] <in.osa>... <out.s>`.
      <name>_osa_test: with an `osa` section, runs every OSA recipe on the
        reference simulator and checks what it does.

    Args:
      name: target name.
      spec: an `isa(...)` struct.
      **kwargs: common attributes (visibility, tags, ...).
    """
    json_target = name + "_json"
    _spec_json(name = json_target, out = name + ".json", spec = json.encode(spec), **kwargs)
    _gen(name = name + "_md", generator = "md", spec = json_target, out = name + ".md", **kwargs)
    _gen(name = name + "_highlight", generator = "highlight", spec = json_target, out = name + "_highlight.json", **kwargs)
    modules = _RUST_MODULES + (["osa"] if spec.osa else [])
    for module in modules:
        _gen(
            name = "%s_rs_%s" % (name, module),
            generator = "rust-" + module,
            spec = json_target,
            out = "%s_rs/%s.rs" % (name, module),
            **kwargs
        )
    rust_library(
        name = name + "_rs",
        crate_name = spec.name,
        crate_root = ":%s_rs_lib" % name,
        srcs = [":%s_rs_%s" % (name, m) for m in modules],
        edition = "2024",
        **kwargs
    )
    for tool in ["asm", "sim"]:
        _gen(
            name = "%s_%s_main" % (name, tool),
            generator = "rust-%s-main" % tool,
            spec = json_target,
            out = "%s_rs/%s_main.rs" % (name, tool),
            **kwargs
        )
        rust_binary(
            name = "%s_%s" % (name, tool),
            srcs = [":%s_%s_main" % (name, tool)],
            edition = "2024",
            deps = [":%s_rs" % name],
            **kwargs
        )
    if spec.osa:
        _gen(name = name + "_osa_main", generator = "rust-osa-main", spec = json_target, out = name + "_rs/osa_main.rs", **kwargs)
        rust_binary(
            name = name + "_osa",
            srcs = [":%s_osa_main" % name],
            edition = "2024",
            deps = [":%s_rs" % name, Label("//onespec/osa")],
            **kwargs
        )
    _gen(name = name + "_corpus_main", generator = "rust-corpus-main", spec = json_target, out = name + "_rs/corpus_main.rs", **kwargs)
    rust_binary(name = name + "_corpus", srcs = [":%s_corpus_main" % name], edition = "2024", deps = [":%s_rs" % name], **kwargs)
    sv = "%s_hw/%s_core.sv" % (name, spec.name)
    _gen(name = name + "_sv", generator = "sv-core", spec = json_target, out = sv, **kwargs)
    _gen(name = name + "_rtl_tb", generator = "rtl-testbench", spec = json_target, out = name + "_hw/tb.cpp", **kwargs)
    verilator_binary(name = name + "_rtl", srcs = [":%s_sv" % name], testbench = ":%s_rtl_tb" % name, top = spec.name + "_core", **kwargs)
    verilator_lint_test(name = name + "_sv_lint_test", size = "small", srcs = [":%s_sv" % name], top = spec.name + "_core", **kwargs)
    sh_test(
        name = name + "_rtl_corpus_test",
        size = "small",
        srcs = [Label("//onespec/rtl:corpus_test.sh")],
        args = ["$(rootpath :%s_corpus)" % name, "$(rootpath :%s_rtl)" % name],
        data = [":%s_corpus" % name, ":%s_rtl" % name],
        **kwargs
    )
    _isa_bundle(
        name = name,
        assembler = name + "_asm",
        crate = name + "_rs",
        crate_name = spec.name,
        doc = name + "_md",
        osa_compiler = name + "_osa" if spec.osa else None,
        rtl = name + "_rtl",
        sv = name + "_sv",
        simulator = name + "_sim",
        spec = json_target,
        **kwargs
    )
    if spec.osa:
        _gen(name = name + "_osa_test_src", generator = "rust-osa-test", spec = json_target, out = name + "_rs/osa_test.rs", **kwargs)
        rust_test(
            name = name + "_osa_test",
            size = "small",
            srcs = [":%s_osa_test_src" % name],
            edition = "2024",
            deps = [":%s_rs" % name, Label("//onespec/osa")],
            **kwargs
        )

def _program_inputs(ctx):
    """The ISA to assemble with, and the sources: a system's symbols first."""
    if bool(ctx.attr.isa) == bool(ctx.attr.system):
        fail("give either `isa` or `system`")
    if ctx.attr.system:
        system = ctx.attr.system[OneSpecSystemInfo]
        return system.isa, [system.symbols] + ctx.files.srcs
    return ctx.attr.isa[OneSpecIsaInfo], ctx.files.srcs

def _assemble(ctx, isa, srcs, out):
    ctx.actions.run(
        executable = isa.assembler,
        arguments = [src.path for src in srcs] + [out.path],
        inputs = srcs,
        outputs = [out],
        mnemonic = "OneSpecAssemble",
        progress_message = "Assembling %{input}",
    )

def _program_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".bin")
    isa, srcs = _program_inputs(ctx)
    _assemble(ctx, isa, srcs, out)
    return [DefaultInfo(files = depset([out]))]

onespec_program = rule(
    implementation = _program_impl,
    doc = """Assembles `srcs`, in order, as one program into <name>.bin.

    Built for an ISA, or for a system: then the system's symbols come first,
    so the program can use them.""",
    attrs = {
        "isa": attr.label(
            providers = [OneSpecIsaInfo],
            doc = "The `onespec` target, e.g. \"//path/to:my_isa\".",
        ),
        "system": attr.label(
            providers = [OneSpecSystemInfo],
            doc = "Or the `onespec_system` target.",
        ),
        "srcs": attr.label_list(mandatory = True, allow_files = True, doc = "The assembly sources."),
    },
)

def _stdin(ctx):
    """The redirection that gives the simulator `stdin`, if there is one."""
    return " < '%s'" % ctx.file.stdin.short_path if ctx.file.stdin else ""

def _program_test_impl(ctx):
    isa, srcs = _program_inputs(ctx)
    if ctx.attr.expect_writes and not ctx.attr.system:
        fail("`expect_writes` needs a `system`")
    runner = ctx.attr.system[OneSpecSystemInfo] if ctx.attr.system else isa
    program = ctx.actions.declare_file(ctx.label.name + ".bin")
    _assemble(ctx, isa, srcs, program)
    args = [runner.simulator.short_path, program.short_path, "--max-steps", str(ctx.attr.max_steps)]
    for register, value in ctx.attr.expect.items():
        args += ["--expect", "%s=%s" % (register, value)]
    expected = []
    for register, target in ctx.attr.expect_writes.items():
        files = target[DefaultInfo].files.to_list()
        if len(files) != 1:
            fail("expect_writes: %s must be exactly one file" % target.label)
        file = files[0]
        expected.append(file)
        args += ["--expect-writes", "%s=%s" % (register, file.short_path)]
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(script, "#!/bin/sh\nexec %s%s\n" % (" ".join(["'%s'" % a for a in args]), _stdin(ctx)), is_executable = True)
    runfiles = ctx.runfiles(files = [program, runner.simulator] + expected + ctx.files.stdin).merge(runner.simulator_runfiles)
    return [DefaultInfo(executable = script, runfiles = runfiles)]

_program_test = rule(
    implementation = _program_test_impl,
    test = True,
    attrs = {
        "expect": attr.string_dict(),
        "expect_writes": attr.string_keyed_label_dict(allow_files = True),
        "isa": attr.label(providers = [OneSpecIsaInfo]),
        "max_steps": attr.int(default = 100000),
        "srcs": attr.label_list(mandatory = True, allow_files = True),
        "stdin": attr.label(allow_single_file = True),
        "system": attr.label(providers = [OneSpecSystemInfo]),
    },
)

def onespec_program_test(name, srcs, isa = None, system = None, expect = {}, expect_writes = {}, max_steps = 100000, stdin = None, **kwargs):
    """Assembles `srcs` as one program and runs it on a simulator.

    Runs on the ISA's simulator, or on a whole system's, with the system's
    symbols available to the program. Passes if the program reaches an
    instruction that jumps to itself within `max_steps` steps, with
    registers as in `expect` and the bytes written to device registers as
    in `expect_writes`.

    Args:
      name: test name.
      srcs: the assembly sources.
      isa: the `onespec` target, e.g. "//path/to:my_isa".
      system: or the `onespec_system` target.
      expect: {register name: value}; any register name or alias, or "pc".
      expect_writes: {"device.REGISTER": file}: the bytes the program must
        write to a system's device register (a contract constant), in
        order.
      max_steps: steps after which the test fails.
      stdin: a file the simulator reads as its standard input, which an
        `//onespec/stdin` device passes to the program.
      **kwargs: common test attributes.
    """
    _program_test(
        name = name,
        expect = {register: str(value) for register, value in expect.items()},
        expect_writes = expect_writes,
        isa = isa,
        system = system,
        max_steps = max_steps,
        srcs = srcs,
        stdin = stdin,
        **kwargs
    )

def _conformance_src_impl(ctx):
    crate = ctx.attr.isa[OneSpecIsaInfo].name
    if ctx.attr.system and ctx.attr.system[OneSpecSystemInfo].isa.name != crate:
        fail("the system's ISA is not the ISA being compared")
    lines = [
        "//! Generated by onespec_conformance_test: `%s` against the reference." % ctx.attr.new_sim,
        "",
        "fn new_sim() -> impl %s::Sim {" % crate,
        "    %s" % ctx.attr.new_sim,
        "}",
        "",
        "#[test]",
        "fn corpus() {",
        "    if let Err(divergence) = %s::conformance::run_corpus(&mut new_sim()) {" % crate,
        "        panic!(\"{divergence}\");",
        "    }",
        "}",
    ]
    for program in ctx.attr.programs:
        lines += [
            "",
            "#[test]",
            "fn program_%s() {" % program,
            "    let program = std::fs::read(env!(\"PROGRAM_%s\")).unwrap();" % program.upper(),
            "    let run = %s::conformance::run_program(&mut new_sim(), &program, %d);" % (crate, ctx.attr.max_steps),
            "    if let Err(divergence) = run {",
            "        panic!(\"{divergence}\");",
            "    }",
            "}",
        ]
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    ctx.actions.write(out, "\n".join(lines) + "\n")
    return [DefaultInfo(files = depset([out]))]

# Writes the test source for `onespec_conformance_test`. Program `p` is
# read from the path in the environment variable PROGRAM_<P>.
_conformance_src = rule(
    implementation = _conformance_src_impl,
    attrs = {
        "isa": attr.label(mandatory = True, providers = [OneSpecIsaInfo]),
        "max_steps": attr.int(mandatory = True),
        "new_sim": attr.string(mandatory = True),
        "programs": attr.string_list(),
        "system": attr.label(providers = [OneSpecSystemInfo]),
    },
)

def onespec_conformance_test(name, isa, sim, new_sim, programs = [], system = None, max_steps = 100000, **kwargs):
    """Checks a simulator against the ISA's generated reference simulator.

    Runs the generated corpus (every instruction with edge-case operands,
    one step each) and each program in lockstep, comparing registers, `pc`,
    memory, and the addresses written after every step. Fails on the first difference, naming it.

    Args:
      name: test name.
      isa: the `onespec` target, e.g. "//path/to:my_isa".
      sim: the Rust target with the simulator; it implements the ISA
        crate's `Sim` trait.
      new_sim: a Rust expression that makes a fresh simulator, e.g.
        "my_sim::Fast::new()".
      programs: assembly programs to run in lockstep.
      system: an `onespec_system` whose symbols the programs use. The
        comparison itself stays on the ISA: the reference has plain memory.
      max_steps: steps after which a program stops, if it has not halted.
      **kwargs: common test attributes.
    """
    names = []
    env = {}
    for src in programs:
        # Named after the file, as an identifier; repeated names get a
        # suffix: fib, fib_2, ...
        base = src.split(":")[-1].split("/")[-1].split(".")[0].lower()
        base = "".join([c if c.isalnum() else "_" for c in base.elems()])
        program, n = base, 1
        for _ in range(len(programs)):
            if program not in names:
                break
            n += 1
            program = "%s_%d" % (base, n)
        names.append(program)
        onespec_program(
            name = "%s_%s" % (name, program),
            isa = None if system else isa,
            system = system,
            srcs = [src],
            testonly = True,
        )
        env["PROGRAM_" + program.upper()] = "$(rootpath :%s_%s)" % (name, program)
    _conformance_src(
        name = name + "_src",
        isa = isa,
        max_steps = max_steps,
        new_sim = new_sim,
        programs = names,
        system = system,
        testonly = True,
    )
    same = native.package_relative_label(sim) == native.package_relative_label(isa)
    rust_test(
        name = name,
        srcs = [":%s_src" % name],
        edition = "2024",
        data = [":%s_%s" % (name, p) for p in names],
        rustc_env = env,
        deps = [isa] if same else [isa, sim],
        **kwargs
    )

def _crate(target):
    """A Rust crate target, as one member of a crate group."""
    return rust_common.dep_variant_info(
        crate_info = target[rust_common.crate_info],
        dep_info = target[rust_common.dep_info],
        build_info = None,
        cc_info = None,
        crate_group_info = None,
    )

def _system_bundle_impl(ctx):
    devices = [d[rust_common.crate_group_info].dep_variant_infos for d in ctx.attr.devices.values()]
    return [
        OneSpecSystemInfo(
            name = ctx.attr.crate_name,
            spec = ctx.file.spec,
            symbols = ctx.file.symbols,
            doc = ctx.file.doc,
            isa = ctx.attr.isa[OneSpecIsaInfo],
            simulator = ctx.executable.simulator,
            simulator_runfiles = ctx.attr.simulator[DefaultInfo].default_runfiles,
            devices = {n: d[OneSpecMmioDeviceInfo] for n, d in ctx.attr.devices.items()},
        ),
        DefaultInfo(files = depset([ctx.file.spec, ctx.file.symbols, ctx.file.doc])),
        # A Rust target that depends on the system gets its crate, the ISA's,
        # and every device's.
        rust_common.crate_group_info(
            dep_variant_infos = depset([_crate(ctx.attr.crate), _crate(ctx.attr.isa)], transitive = devices),
        ),
    ]

# The target named after the system: one place to get everything from.
_system_bundle = rule(
    implementation = _system_bundle_impl,
    attrs = {
        "crate": attr.label(mandatory = True, providers = [rust_common.crate_info]),
        "crate_name": attr.string(mandatory = True),
        "devices": attr.string_keyed_label_dict(providers = [OneSpecMmioDeviceInfo]),
        "doc": attr.label(mandatory = True, allow_single_file = True),
        "isa": attr.label(mandatory = True, providers = [OneSpecIsaInfo]),
        "simulator": attr.label(mandatory = True, executable = True, cfg = "target"),
        "spec": attr.label(mandatory = True, allow_single_file = True),
        "symbols": attr.label(mandatory = True, allow_single_file = True),
    },
)

def _label(label):
    """A label as text, as people write it: `//pkg:dev` in the main repo."""
    text = str(label)
    return text[2:] if text.startswith("@@//") else text

def _system_json_impl(ctx):
    raw = ctx.actions.declare_file(ctx.attr.out + ".raw")
    ctx.actions.write(raw, ctx.attr.spec)
    out = ctx.actions.declare_file(ctx.attr.out)
    isa = ctx.attr.isa[OneSpecIsaInfo].spec

    # What the tool needs to know of each placed device, by instance name.
    devices = ctx.actions.declare_file(ctx.attr.out + ".devices")
    infos = {n: d[OneSpecMmioDeviceInfo] for n, d in ctx.attr.devices.items()}
    ctx.actions.write(devices, json.encode({
        n: {
            "contract": info.contract.spec.path,
            "contract_crate": info.contract_crate,
            "contract_label": info.contract_label,
            "logic_crate": info.logic_crate,
            "logic_label": info.logic_label,
        }
        for n, info in infos.items()
    }))
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = ["check-system", raw.path, isa.path, devices.path, out.path],
        inputs = [raw, isa, devices] + [info.contract.spec for info in infos.values()],
        outputs = [out],
        mnemonic = "OneSpecCheckSystem",
        progress_message = "Checking system %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_system_json = rule(
    implementation = _system_json_impl,
    attrs = {
        "devices": attr.string_keyed_label_dict(
            providers = [OneSpecMmioDeviceInfo],
            doc = "Each instance's name, to its device.",
        ),
        "isa": attr.label(mandatory = True, providers = [OneSpecIsaInfo]),
        "out": attr.string(mandatory = True),
        "spec": attr.string(mandatory = True),
        "_tool": attr.label(default = "//onespec/tool:onespec", executable = True, cfg = "exec"),
    },
)

# Modules of a system's generated Rust crate; "lib" is the crate root.
_SYSTEM_MODULES = ["lib", "system"]

def onespec_system(name, isa, spec, **kwargs):
    """Turns a system spec into build targets.

    Targets:
      <name>: the system. Provides `OneSpecSystemInfo` for the other
        `onespec_*` rules, and is a Rust crate with the generated modules,
        named after the spec, so Rust targets can depend on it.
      <name>_json: the checked system as JSON (<name>.json), including the
        checked ISA. Building it fails if the system is invalid.
      <name>_md: the reference document (<name>.md): the address map and
        every device.
      <name>_rs: a Rust crate named after the spec, with the generated
        modules; <name>_rs_<module> is the source of each.
      <name>_sim: simulator of the whole system, like the ISA's, also
        printing the bytes written to each device register and each level
        output; `--expect-writes DEVICE.REGISTER=FILE` checks one.
      <name>_symbols: the symbols programs build against (<name>.s): each
        device's base address and size, as `SERIAL = 0x...` and
        `SERIAL_SIZE = 0x...`, and each of its constants, as
        `SERIAL_DATA = 0x...`.

    Args:
      name: target name.
      isa: the `onespec` target whose bus the devices sit on.
      spec: a `system(...)` struct.
      **kwargs: common attributes (visibility, tags, ...).
    """

    # Device labels, written relative to this package, made absolute for
    # the docs and for the dependencies below.
    placed = [
        struct(base = d.base, name = d.name, device = _label(native.package_relative_label(d.device)))
        for d in spec.devices
    ]
    spec = struct(name = spec.name, doc = spec.doc, devices = placed)
    devices = {d.device: None for d in placed}.keys()
    json_target = name + "_json"
    _system_json(
        name = json_target,
        devices = {d.name: d.device for d in placed},
        isa = isa,
        out = name + ".json",
        spec = json.encode(spec),
        **kwargs
    )
    _gen(name = name + "_symbols", generator = "symbols", spec = json_target, out = name + ".s", **kwargs)
    _gen(name = name + "_md", generator = "system-md", spec = json_target, out = name + ".md", **kwargs)
    for module in _SYSTEM_MODULES:
        _gen(
            name = "%s_rs_%s" % (name, module),
            generator = "rust-system-" + module,
            spec = json_target,
            out = "%s_rs/%s.rs" % (name, module),
            **kwargs
        )
    rust_library(
        name = name + "_rs",
        crate_name = spec.name,
        crate_root = ":%s_rs_lib" % name,
        srcs = [":%s_rs_%s" % (name, m) for m in _SYSTEM_MODULES],
        edition = "2024",
        deps = [isa] + devices,
        **kwargs
    )
    _gen(
        name = name + "_sim_main",
        generator = "rust-system-sim-main",
        spec = json_target,
        out = name + "_rs/sim_main.rs",
        **kwargs
    )
    rust_binary(
        name = name + "_sim",
        srcs = [":%s_sim_main" % name],
        edition = "2024",
        deps = [isa, ":%s_rs" % name] + devices,
        **kwargs
    )
    _system_bundle(
        name = name,
        crate = name + "_rs",
        crate_name = spec.name,
        devices = {d.name: d.device for d in placed},
        doc = name + "_md",
        isa = isa,
        simulator = name + "_sim",
        spec = json_target,
        symbols = name + "_symbols",
        **kwargs
    )

def _contract_bundle_impl(ctx):
    crate = ctx.attr.crate
    return [
        OneSpecMmioContractInfo(name = ctx.attr.contract_name, spec = ctx.file.spec, sv_package = ctx.file.sv_package),
        DefaultInfo(files = depset([ctx.file.spec])),
        # Forwarded, so that a device's logic can depend on the contract.
        crate[rust_common.crate_info],
        crate[rust_common.dep_info],
    ]

_contract_bundle = rule(
    implementation = _contract_bundle_impl,
    attrs = {
        "contract_name": attr.string(mandatory = True),
        "crate": attr.label(mandatory = True, providers = [rust_common.crate_info]),
        "spec": attr.label(mandatory = True, allow_single_file = True),
        "sv_package": attr.label(mandatory = True, allow_single_file = [".sv"]),
    },
)

def onespec_mmio_contract(name, spec, **kwargs):
    """Turns an MMIO contract into build targets.

    Targets:
      <name>: the contract. Provides `OneSpecMmioContractInfo`, and is the
        Rust crate `<contract>_contract` that a device's logic implements:
        the device's word, size, and named offsets, and a trait with
        `read`, `write`, and one method per port.
      <name>_json: the checked contract as JSON.
      <name>_sv_package: its constants as a SystemVerilog package,
        `<contract>_contract`, for a hand-written device to import.
      <name>_sv_skeleton: where a hand-written device in SystemVerilog
        starts: the module `<contract>_device`, with every port.

    Args:
      name: target name.
      spec: an `mmio_contract(...)` struct.
      **kwargs: common attributes (visibility, tags, ...).
    """
    _spec_json(name = name + "_json", check = "check-contract", out = name + ".json", spec = json.encode(spec), **kwargs)
    _gen(name = name + "_rs_lib", generator = "rust-contract", spec = name + "_json", out = name + "_rs/lib.rs", **kwargs)
    rust_library(
        name = name + "_rs",
        crate_name = spec.name + "_contract",
        srcs = [":%s_rs_lib" % name],
        edition = "2024",
        **kwargs
    )
    hw = "%s_hw/%s" % (name, spec.name)
    _gen(name = name + "_sv_package", generator = "sv-contract-package", spec = name + "_json", out = hw + "_contract.sv", **kwargs)
    _gen(name = name + "_sv_skeleton", generator = "sv-contract-skeleton", spec = name + "_json", out = hw + "_device.skeleton.sv", **kwargs)
    _contract_bundle(
        name = name,
        contract_name = spec.name,
        crate = name + "_rs",
        spec = name + "_json",
        sv_package = name + "_sv_package",
        **kwargs
    )

def _mmio_device_impl(ctx):
    contract, logic = ctx.attr.contract, ctx.attr.logic
    crates = [_crate(contract), _crate(logic)]
    return [
        OneSpecMmioDeviceInfo(
            contract = contract[OneSpecMmioContractInfo],
            contract_crate = contract[rust_common.crate_info].name,
            contract_label = _label(contract.label),
            logic_label = _label(logic.label),
            logic_crate = logic[rust_common.crate_info].name,
            rtl = [contract[OneSpecMmioContractInfo].sv_package, ctx.file.rtl] if ctx.file.rtl else None,
            spec = ctx.file.spec,
        ),
        # Both crates, so that a dependent sees the contract's trait and the
        # logic's type through the device alone.
        rust_common.crate_group_info(dep_variant_infos = depset(crates)),
        # Building the device builds its logic.
        DefaultInfo(files = depset(
            [contract[OneSpecMmioContractInfo].spec],
            transitive = [logic[DefaultInfo].files],
        )),
    ]

_mmio_device = rule(
    implementation = _mmio_device_impl,
    attrs = {
        "contract": attr.label(
            mandatory = True,
            providers = [OneSpecMmioContractInfo, rust_common.crate_info],
            doc = "The `onespec_mmio_contract` target.",
        ),
        "logic": attr.label(
            mandatory = True,
            providers = [rust_common.crate_info],
            doc = "The Rust library with the logic.",
        ),
        "rtl": attr.label(allow_single_file = [".sv"], doc = "The device in SystemVerilog."),
        "spec": attr.label(allow_single_file = [".json"], doc = "A simple device's checked spec."),
    },
)

def _device_check_impl(ctx):
    info = ctx.attr.device[OneSpecMmioDeviceInfo]
    ty = "".join([w[0].upper() + w[1:] for w in info.contract.name.split("_") if w])
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    ctx.actions.write(out, """//! Checks that the device's logic implements its contract.

#![no_std]

#[allow(dead_code)]
fn implements<T: {contract}::{ty}>() {{}}

#[allow(dead_code)]
fn check() {{
    implements::<{logic}::{ty}>();
}}
""".format(contract = info.contract_crate, logic = info.logic_crate, ty = ty))
    return [DefaultInfo(files = depset([out]))]

_device_check = rule(
    implementation = _device_check_impl,
    attrs = {"device": attr.label(mandatory = True, providers = [OneSpecMmioDeviceInfo])},
)

def onespec_mmio_device(name, contract, logic, rtl = None, **kwargs):
    """An MMIO device: a contract, and the logic that implements it.

    The logic is a Rust library that depends on the contract's crate and,
    at its root, defines a type named after the contract (`uart` -> `Uart`)
    that implements the contract's trait. Systems place devices; Rust
    targets that depend on a device get both crates. `rtl`, if given, is
    the device in SystemVerilog: module `<contract>_device`, as the
    contract's `_sv_skeleton` starts it, importing `<contract>_contract`.

    Targets:
      <name>: the device. Provides `OneSpecMmioDeviceInfo`; building it
        builds the logic.
      <name>_check: a library that compiles only if the logic implements
        the contract.

    Args:
      name: target name.
      contract: the `onespec_mmio_contract` target.
      logic: the Rust library with the logic.
      rtl: the device's SystemVerilog file, if it has one.
      **kwargs: common attributes (visibility, tags, ...).
    """
    _mmio_device(name = name, contract = contract, logic = logic, rtl = rtl, **kwargs)
    _device_check(name = name + "_check_src", device = name, **kwargs)
    rust_library(
        name = name + "_check",
        srcs = [":%s_check_src" % name],
        crate_root = ":%s_check_src" % name,
        edition = "2024",
        deps = [name],
        **kwargs
    )

def onespec_simple_mmio_device(name, spec, **kwargs):
    """A simple MMIO device: its contract and its logic, both from its spec.

    Targets:
      <name>: the device, as `onespec_mmio_device` makes it.
      <name>_contract: its contract (see `onespec_mmio_contract`).
      <name>_logic: the Rust crate `<device>_logic`, generated from the
        semantics.
      <name>_json: the checked device as JSON.
      <name>_sv: the device in SystemVerilog, module `<device>_device`.
      <name>_sv_lint_test: Verilator finds nothing to warn about in it.

    Args:
      name: target name.
      spec: a `simple_mmio_device(...)` struct.
      **kwargs: common attributes (visibility, tags, ...).
    """
    contract = struct(
        name = spec.name,
        size = spec.size,
        word_bits = spec.word_bits,
        consts = spec.consts,
        ports = spec.ports,
        irq = spec.irq.strip() != "",
        doc = spec.doc,
    )
    onespec_mmio_contract(name = name + "_contract", spec = contract, **kwargs)
    _spec_json(name = name + "_json", check = "check-simple-device", out = name + ".json", spec = json.encode(spec), **kwargs)
    _gen(name = name + "_logic_lib", generator = "rust-simple-logic", spec = name + "_json", out = name + "_logic/lib.rs", **kwargs)
    rust_library(
        name = name + "_logic",
        crate_name = spec.name + "_logic",
        srcs = [":%s_logic_lib" % name],
        edition = "2024",
        deps = [":%s_contract" % name],
        **kwargs
    )
    module = spec.name + "_device"
    _gen(name = name + "_sv", generator = "sv-device", spec = name + "_json", out = "%s_hw/%s.sv" % (name, module), **kwargs)
    verilator_lint_test(name = name + "_sv_lint_test", size = "small", srcs = [":%s_sv" % name], top = module, **kwargs)
    _mmio_device(name = name, contract = name + "_contract", logic = name + "_logic", rtl = name + "_sv", spec = name + "_json", **kwargs)

OsaLibraryInfo = provider(
    doc = "OSA sources to compile along with a program.",
    fields = {"srcs": "depset of .osa files, dependencies first."},
)

def _osa_srcs(ctx):
    deps = [d[OsaLibraryInfo].srcs for d in ctx.attr.deps]
    return depset(ctx.files.srcs, transitive = deps, order = "postorder")

def _osa_library_impl(ctx):
    srcs = _osa_srcs(ctx)
    return [OsaLibraryInfo(srcs = srcs), DefaultInfo(files = srcs)]

osa_library = rule(
    implementation = _osa_library_impl,
    doc = "OSA sources, such as `@onespec//onespec/osa:arith`, for programs to depend on.",
    attrs = {
        "deps": attr.label_list(providers = [OsaLibraryInfo], doc = "Other `osa_library` targets."),
        "srcs": attr.label_list(allow_files = [".osa"], doc = "The OSA sources."),
    },
)

def _osa_compile(ctx, out, interpret = False):
    """Compiles the program's sources into `out`: assembly, or with
    `interpret`, what the interpreter says `main` returns. Returns the ISA."""
    isa = ctx.attr.system[OneSpecSystemInfo].isa if ctx.attr.system else ctx.attr.isa[OneSpecIsaInfo]
    if not isa.osa_compiler:
        fail("ISA %s has no osa section" % isa.name)
    symbols = [ctx.attr.system[OneSpecSystemInfo].symbols] if ctx.attr.system else []
    srcs = _osa_srcs(ctx).to_list()
    args = ["--symbols", symbols[0].path] if symbols else []
    args += ["--stack-top", ctx.attr.stack_top] + (["--interpret"] if interpret else [])
    ctx.actions.run(
        executable = isa.osa_compiler,
        arguments = args + [src.path for src in srcs] + [out.path],
        inputs = symbols + srcs,
        outputs = [out],
        mnemonic = "OsaInterpret" if interpret else "OsaCompile",
        progress_message = ("Interpreting" if interpret else "Compiling") + " %{label}",
    )
    return isa

def _osa_binary_impl(ctx):
    if bool(ctx.attr.isa) == bool(ctx.attr.system):
        fail("give either `isa` or `system`")
    asm = ctx.actions.declare_file(ctx.label.name + ".s")
    program = ctx.actions.declare_file(ctx.label.name + ".bin")
    isa = _osa_compile(ctx, asm)
    _assemble(ctx, isa, [asm], program)
    return [DefaultInfo(files = depset([program])), OutputGroupInfo(asm = depset([asm]))]

_OSA_ATTRS = {
    "deps": attr.label_list(providers = [OsaLibraryInfo], doc = "`osa_library` targets, such as `@onespec//onespec/osa:arith`."),
    "isa": attr.label(providers = [OneSpecIsaInfo], doc = "The `onespec` target, which needs an `osa` section."),
    "srcs": attr.label_list(allow_files = [".osa"], doc = "The OSA sources."),
    "stack_top": attr.string(default = "0", doc = "Where the stack starts, e.g. \"RAM + RAM_SIZE\"; 0 is the top of memory."),
    "system": attr.label(providers = [OneSpecSystemInfo], doc = "Or the `onespec_system` target, whose symbols programs use."),
}

osa_binary = rule(
    implementation = _osa_binary_impl,
    doc = "Compiles an OSA program into <name>.s and assembles it into <name>.bin.",
    attrs = _OSA_ATTRS,
)

def _osa_test_impl(ctx):
    if bool(ctx.attr.isa) == bool(ctx.attr.system):
        fail("give either `isa` or `system`")
    if ctx.attr.stdin and not ctx.attr.system:
        fail("`stdin` needs a `system`")
    asm = ctx.actions.declare_file(ctx.label.name + ".s")
    program = ctx.actions.declare_file(ctx.label.name + ".bin")
    isa = _osa_compile(ctx, asm)
    _assemble(ctx, isa, [asm], program)
    runner = ctx.attr.system[OneSpecSystemInfo] if ctx.attr.system else isa
    args = ["'%s'" % a for a in [runner.simulator.short_path, program.short_path, "--max-steps", str(ctx.attr.max_steps)]]
    expected = []

    # On a bare ISA, the interpreter's answer checks the compiler; it knows
    # nothing of a system's devices.
    if ctx.attr.isa:
        answer = ctx.actions.declare_file(ctx.label.name + ".answer")
        _osa_compile(ctx, answer, interpret = True)
        expected.append(answer)
        args.append("--expect \"$(cat '%s')\"" % answer.short_path)
    for register, value in ctx.attr.expect.items():
        args.append("--expect '%s=%s'" % (register, value))
    for register, target in ctx.attr.expect_writes.items():
        file = target[DefaultInfo].files.to_list()[0]
        expected.append(file)
        args.append("--expect-writes '%s=%s'" % (register, file.short_path))
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(script, "#!/bin/sh\nexec %s%s\n" % (" ".join(args), _stdin(ctx)), is_executable = True)
    runfiles = ctx.runfiles(files = [program, runner.simulator] + expected + ctx.files.stdin).merge(runner.simulator_runfiles)
    return [DefaultInfo(executable = script, runfiles = runfiles)]

_osa_test = rule(
    implementation = _osa_test_impl,
    test = True,
    attrs = dict(_OSA_ATTRS, **{
        "expect": attr.string_dict(),
        "expect_writes": attr.string_keyed_label_dict(allow_files = True),
        "max_steps": attr.int(default = 1000000),
        "stdin": attr.label(allow_single_file = True),
    }),
)

def osa_test(name, expect = {}, **kwargs):
    """Compiles an OSA program and runs it on a simulator.

    On an ISA (`isa`), the program must halt with `main` returning what
    OSA's interpreter says it does: the compiler translated it faithfully.
    On a system (`system`), whose devices the interpreter knows nothing of,
    the test checks only what it is given.

    Args:
      name: test name.
      expect: {register name: value} the program must halt with.
      **kwargs: the attributes of `osa_binary`, and `expect_writes`
        ({"device.REGISTER": file}: the bytes the program must write there,
        on a system), `stdin` (a file the system's simulator reads as its
        standard input), `max_steps`, and common test attributes.
    """
    _osa_test(name = name, expect = {register: str(value) for register, value in expect.items()}, **kwargs)

def _diff_test_impl(ctx):
    if bool(ctx.attr.isa) == bool(ctx.attr.system):
        fail("give either `isa` or `system`")
    runner = ctx.attr.system[OneSpecSystemInfo] if ctx.attr.system else ctx.attr.isa[OneSpecIsaInfo]
    programs = []
    for target in ctx.attr.programs:
        programs += [f for f in target[DefaultInfo].files.to_list() if f.extension == "bin"]
    if len(programs) != 2:
        fail("programs: give exactly two programs (.bin)")
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    args = [ctx.file._script.short_path, runner.simulator.short_path, str(ctx.attr.max_steps)]
    args += [p.short_path for p in programs] + ctx.attr.compare
    ctx.actions.write(script, "#!/bin/sh\nexec %s\n" % " ".join(["'%s'" % a for a in args]), is_executable = True)
    runfiles = ctx.runfiles(files = programs + [runner.simulator, ctx.file._script]).merge(runner.simulator_runfiles)
    return [DefaultInfo(executable = script, runfiles = runfiles)]

onespec_diff_test = rule(
    implementation = _diff_test_impl,
    test = True,
    doc = """Runs two programs, say an OSA program and its hand-written
    assembly, and checks that both halt, with the same values in `compare`:
    registers, such as "a0", or the bytes written to a system's device
    registers, such as "console.DATA".""",
    attrs = {
        "compare": attr.string_list(mandatory = True, doc = "Register names or DEVICE.REGISTER device registers."),
        "isa": attr.label(providers = [OneSpecIsaInfo]),
        "max_steps": attr.int(default = 10000000),
        "programs": attr.label_list(mandatory = True, doc = "Two `onespec_program` or `osa_binary` targets."),
        "system": attr.label(providers = [OneSpecSystemInfo]),
        "_script": attr.label(default = "//onespec:diff_test.sh", allow_single_file = True),
    },
)

def _playground_src_impl(ctx):
    if bool(ctx.attr.isa) == bool(ctx.attr.system):
        fail("give either `isa` or `system`")
    spec = ctx.attr.system[OneSpecSystemInfo].spec if ctx.attr.system else ctx.attr.isa[OneSpecIsaInfo].spec
    generator = "rust-system-playground" if ctx.attr.system else "rust-playground"
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [generator, spec.path, out.path],
        inputs = [spec],
        outputs = [out],
        mnemonic = "OneSpecGen",
        progress_message = "Generating %{output}",
    )
    return [DefaultInfo(files = depset([out]))]

_playground_src = rule(
    implementation = _playground_src_impl,
    attrs = {
        "isa": attr.label(providers = [OneSpecIsaInfo]),
        "system": attr.label(providers = [OneSpecSystemInfo]),
        "_tool": attr.label(default = "//onespec/tool:onespec", executable = True, cfg = "exec"),
    },
)

def onespec_playground(name, title, isa = None, system = None, stack_top = "0", example = None, **kwargs):
    """A playground in the browser: write a program, in OSA or assembly, and
    run it on the ISA's or system's simulator, compiled to WebAssembly.

    Targets:
      <name>: `bazel run` serves the playground on http://127.0.0.1:8000/.
      <name>_rs: the playground as a Rust library (crate `<name>`), with
        `report(Mode, source)`, for tests.
      <name>_lib: the same, as a shared library.
      <name>_wasm: the shared library as WebAssembly (<name>_wasm.wasm).

    Args:
      name: target name; also the crate's name.
      title: what the page calls the ISA or system, e.g. "Iota board".
      isa: the `onespec` target.
      system: or the `onespec_system` target, whose symbols programs use.
      stack_top: where OSA programs' stack starts, e.g. "RAM + RAM_SIZE".
      example: a program the page starts with.
      **kwargs: common attributes (visibility, tags, ...).
    """
    _playground_src(name = name + "_src", isa = isa, system = system, **kwargs)
    crate = dict(
        crate_name = name,
        crate_root = ":%s_src" % name,
        srcs = [":%s_src" % name],
        edition = "2024",
        rustc_env = {"OSA_STACK_TOP": stack_top},
        deps = [isa or system, Label("//onespec/osa")],
    )
    rust_library(name = name + "_rs", **dict(crate, **kwargs))
    rust_shared_library(name = name + "_lib", **dict(crate, **kwargs))
    wasm(name = name + "_wasm", lib = name + "_lib", **kwargs)
    page = Label("//onespec/web:playground.html")
    rust_binary(
        name = name,
        srcs = [Label("//onespec/web:serve.rs")],
        edition = "2024",
        data = [page, name + "_wasm"] + ([example] if example else []),
        args = [
            # Bazel splits args as a shell would.
            "'%s'" % title,
            "$(rootpath %s)" % page,
            "$(rootpath :%s_wasm)" % name,
            "$(rootpath %s)" % example if example else "",
        ],
        **kwargs
    )

def _rtl_test_impl(ctx):
    isa = ctx.attr.isa[OneSpecIsaInfo]
    program = [f for f in ctx.attr.program[DefaultInfo].files.to_list() if f.extension == "bin"]
    if len(program) != 1:
        fail("program: give one program (.bin)")
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    check = ctx.file._script
    ctx.actions.write(script, "#!/bin/sh\nexec '%s' '%s' '%s' '%s' %d\n" % (
        check.short_path,
        isa.rtl.short_path,
        isa.simulator.short_path,
        program[0].short_path,
        ctx.attr.max_steps,
    ), is_executable = True)
    runfiles = ctx.runfiles(files = program + [isa.rtl, isa.simulator, check])
    runfiles = runfiles.merge_all([isa.rtl_runfiles, isa.simulator_runfiles])
    return [DefaultInfo(executable = script, runfiles = runfiles)]

onespec_rtl_test = rule(
    implementation = _rtl_test_impl,
    test = True,
    doc = """Runs `program` on the ISA's generated core, in Verilator, and on
    its simulator, and checks that both retire the same instructions with
    the same register changes.""",
    attrs = {
        "isa": attr.label(mandatory = True, providers = [OneSpecIsaInfo]),
        "max_steps": attr.int(default = 100000),
        "program": attr.label(mandatory = True, doc = "An `onespec_program` or `osa_binary` target."),
        "_script": attr.label(default = "//onespec/rtl:trace_test.sh", allow_single_file = True),
    },
)

def _system_rtl_src_impl(ctx):
    system = ctx.attr.system[OneSpecSystemInfo]
    top = ctx.actions.declare_file("%s_hw/%s_top.sv" % (ctx.label.name, system.name))
    testbench = ctx.actions.declare_file(ctx.label.name + "_hw/tb.cpp")
    for generator, out in [("sv-system", top), ("rtl-system-testbench", testbench)]:
        ctx.actions.run(
            executable = ctx.executable._tool,
            arguments = [generator, system.spec.path, out.path],
            inputs = [system.spec],
            outputs = [out],
            mnemonic = "OneSpecGen",
            progress_message = "Generating %{output}",
        )
    # Each device's files, its contract's package first; each file once.
    devices = {}
    for d in system.devices.values():
        if not d.rtl:
            fail("device %s has no SystemVerilog yet" % d.contract.name)
        for f in d.rtl:
            devices[f.path] = f
    srcs = [top, system.isa.sv] + devices.values()
    return [DefaultInfo(files = depset(srcs)), OutputGroupInfo(testbench = depset([testbench]))]

_system_rtl_src = rule(
    implementation = _system_rtl_src_impl,
    attrs = {
        "system": attr.label(mandatory = True, providers = [OneSpecSystemInfo]),
        "_tool": attr.label(default = "//onespec/tool:onespec", executable = True, cfg = "exec"),
    },
)

def onespec_system_rtl(name, system, programs = [], stdin = {}, max_steps = 1000000, **kwargs):
    """A system in SystemVerilog: its top module, the ISA's core, and every
    device's module, built with a testbench in Verilator, and checked on
    `programs` against the system's simulator. Every device needs
    SystemVerilog: simple devices have it.

    Targets:
      <name>: the system in Verilator: `<name> program.bin` prints a trace,
        with each instruction's writes and the level outputs it changed,
        then each level output.
      <name>_src: the SystemVerilog, top module `<system>_top`.
      <name>_lint_test: Verilator finds nothing to warn about.
      <name>_<program>_test: each program leaves the same trace, writes
        and level output changes included, as on the simulator.

    Args:
      name: target name.
      system: the `onespec_system` target.
      programs: `onespec_program` or `osa_binary` targets, built for the system.
      stdin: {program: file}: more programs, each checked like those in
        `programs`, with both of its runs reading `file` as standard input,
        which an `//onespec/stdin` device passes to the program.
      max_steps: steps after which a program run stops.
      **kwargs: common attributes (visibility, tags, ...).
    """
    label = native.package_relative_label(system)
    _system_rtl_src(name = name + "_src", system = system, **kwargs)
    native.filegroup(name = name + "_tb", srcs = [":%s_src" % name], output_group = "testbench", **kwargs)
    verilator_binary(name = name, srcs = [":%s_src" % name], testbench = ":%s_tb" % name, **kwargs)
    verilator_lint_test(name = name + "_lint_test", size = "small", srcs = [":%s_src" % name], **kwargs)
    simulator = label.same_package_label(label.name + "_sim")
    for program, input in [(p, None) for p in programs] + stdin.items():
        program_label = native.package_relative_label(program)
        args = ["$(rootpath :%s)" % name, "$(rootpath %s)" % simulator, "$(rootpath %s)" % program, str(max_steps)]
        data = [":" + name, simulator, program]
        if input:
            args.append("$(rootpath %s)" % input)
            data.append(input)
        sh_test(
            name = "%s_%s_test" % (name, program_label.name),
            size = "small",
            srcs = [Label("//onespec/rtl:trace_test.sh")],
            args = args,
            data = data,
            **kwargs
        )

def _flashed_rtl_src_impl(ctx):
    system = ctx.attr.system[OneSpecSystemInfo]
    parts = {}
    for n, d in system.devices.items():
        if not d.rtl:
            fail("device %s has no SystemVerilog yet" % d.contract.name)
        parts[n] = struct(spec = d.spec.path if d.spec else None, rtl = [f.path for f in d.rtl])
    parts_json = ctx.actions.declare_file(ctx.label.name + "_parts.json")
    ctx.actions.write(parts_json, json.encode(struct(core = system.isa.sv.path, devices = parts)))
    # Named after its top module, as Verilator names the model after the file.
    sv = ctx.actions.declare_file("%s/%s_top.sv" % (ctx.label.name, system.name))
    inputs = [system.spec, ctx.file.program, parts_json, system.isa.sv]
    for d in system.devices.values():
        inputs += d.rtl + ([d.spec] if d.spec else [])
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = ["sv-flashed", system.spec.path, ctx.file.program.path, parts_json.path, sv.path],
        inputs = depset(inputs),
        outputs = [sv],
        mnemonic = "OneSpecFlash",
        progress_message = "Flashing %{input} into %{output}",
    )
    testbench = ctx.actions.declare_file(ctx.label.name + "_tb.cpp")
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = ["rtl-flashed-testbench", system.spec.path, testbench.path],
        inputs = [system.spec],
        outputs = [testbench],
        mnemonic = "OneSpecGen",
        progress_message = "Generating %{output}",
    )
    return [DefaultInfo(files = depset([sv])), OutputGroupInfo(testbench = depset([testbench]))]

_flashed_rtl_src = rule(
    implementation = _flashed_rtl_src_impl,
    attrs = {
        "program": attr.label(mandatory = True, allow_single_file = True),
        "system": attr.label(mandatory = True, providers = [OneSpecSystemInfo]),
        "_tool": attr.label(default = "//onespec/tool:onespec", executable = True, cfg = "exec"),
    },
)

def onespec_flashed_rtl(name, system, program, stdin = None, max_steps = 1000000, **kwargs):
    """A system holding a program from the start, as one SystemVerilog
    file: its memories start out holding what loading the program leaves
    there, worked out from each device's spec, so there is nothing to load.
    The program may only reach simple devices, and only change their arrays.

    Targets:
      <name>_src: the one file, `<name>_src/<system>_top.sv`, top module
        `<system>_top`.
      <name>: it in Verilator: `<name> [max steps]` prints a trace, as
        `onespec_system_rtl`'s does.
      <name>_lint_test: Verilator finds nothing to warn about.
      <name>_test: it leaves the same trace as the system's simulator does
        loading the program.

    Args:
      name: target name.
      system: the `onespec_system` target.
      program: an `onespec_program` or `osa_binary` target, built for the system.
      stdin: a file both runs read as standard input, for an
        `//onespec/stdin` device; by default none.
      max_steps: steps after which the runs stop.
      **kwargs: common attributes (visibility, tags, ...).
    """
    label = native.package_relative_label(system)
    _flashed_rtl_src(name = name + "_src", system = system, program = program, **kwargs)
    native.filegroup(name = name + "_tb", srcs = [":%s_src" % name], output_group = "testbench", **kwargs)
    verilator_binary(name = name, srcs = [":%s_src" % name], testbench = ":%s_tb" % name, **kwargs)
    verilator_lint_test(name = name + "_lint_test", size = "small", srcs = [":%s_src" % name], **kwargs)
    simulator = label.same_package_label(label.name + "_sim")
    sh_test(
        name = name + "_test",
        size = "small",
        srcs = [Label("//onespec/rtl:trace_test.sh")],
        args = [
            "$(rootpath :%s)" % name,
            "$(rootpath %s)" % simulator,
            "$(rootpath %s)" % program,
            str(max_steps),
            "$(rootpath %s)" % stdin if stdin else "/dev/null",
            "flashed",
        ],
        data = [":" + name, simulator, program] + ([stdin] if stdin else []),
        **kwargs
    )
