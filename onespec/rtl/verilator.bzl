"""Rules that run Verilator: lint SystemVerilog, and build it with a C++
testbench into a program. Verilator comes from the Bazel Central Registry,
built from source, and the C++ it writes is compiled by Bazel's C++
toolchain, so neither Verilator nor make comes from the host."""

load("@rules_cc//cc:defs.bzl", "cc_binary", "cc_library")

_TOOL = {
    "_verilator": attr.label(default = "@verilator//:verilator", executable = True, cfg = "exec"),
    # Verilator reads its own library and waivers under VERILATOR_ROOT.
    "_includes": attr.label(default = "@verilator//:verilator_includes"),
}

def _root(ctx, short = False):
    """VERILATOR_ROOT: the directory above `include/verilated_std.sv`."""
    std = [f for f in ctx.files._includes if f.basename == "verilated_std.sv"][0]
    return (std.short_path if short else std.path).rsplit("/", 2)[0]

def _top(ctx):
    """The top module's flag; without one, Verilator finds the module that
    nothing instantiates."""
    return ["--top-module", ctx.attr.top] if ctx.attr.top else []

def _lint_test_impl(ctx):
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    flags = _top(ctx) + ["'%s'" % f.short_path for f in ctx.files.srcs]
    ctx.actions.write(script, "#!/bin/sh\nVERILATOR_ROOT='%s' exec '%s' --lint-only -Wall %s\n" % (
        _root(ctx, short = True),
        ctx.executable._verilator.short_path,
        " ".join(flags),
    ), is_executable = True)
    runfiles = ctx.runfiles(files = ctx.files.srcs + ctx.files._includes)
    runfiles = runfiles.merge(ctx.attr._verilator[DefaultInfo].default_runfiles)
    return [DefaultInfo(executable = script, runfiles = runfiles)]

verilator_lint_test = rule(
    implementation = _lint_test_impl,
    test = True,
    doc = "Passes if Verilator finds nothing to warn about in `srcs`.",
    attrs = {
        "srcs": attr.label_list(mandatory = True, allow_files = [".sv"]),
        "top": attr.string(doc = "The top module; by default, the one nothing instantiates."),
    } | _TOOL,
)

def _verilate_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add_all(["--cc", "-Mdir", out.path] + _top(ctx))
    args.add_all(ctx.files.srcs)
    ctx.actions.run_shell(
        # Only the C++ is kept: makefiles and dependency lists are for
        # Verilator's own build, which Bazel's replaces.
        command = "\"$@\" >/dev/null && find '%s' -type f ! -name '*.cpp' ! -name '*.h' -delete" % out.path,
        arguments = [ctx.executable._verilator.path, args],
        inputs = ctx.files.srcs + ctx.files._includes,
        tools = [ctx.executable._verilator],
        outputs = [out],
        env = {"VERILATOR_ROOT": _root(ctx)},
        mnemonic = "Verilate",
        progress_message = "Verilating %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_verilate = rule(
    implementation = _verilate_impl,
    doc = "SystemVerilog `srcs` as C++: a directory holding `V<top module>.h`.",
    attrs = {
        "srcs": attr.label_list(mandatory = True, allow_files = [".sv"]),
        "top": attr.string(),
    } | _TOOL,
)

def verilator_binary(name, srcs, testbench, top = None, **kwargs):
    """SystemVerilog `srcs`, with `top` as the top module, and a C++
    `testbench` that drives it, built into one program.

    Args:
      name: target name.
      srcs: the SystemVerilog.
      testbench: the C++, which includes `V<top module>.h`.
      top: the top module; by default, the one nothing instantiates.
      **kwargs: common attributes (visibility, tags, ...).
    """
    _verilate(name = name + "_cpp", srcs = srcs, top = top, **kwargs)
    cc_library(
        name = name + "_model",
        srcs = [":%s_cpp" % name],
        hdrs = [":%s_cpp" % name],
        includes = [name + "_cpp"],
        # Verilator's C++ is not ours to warn about.
        copts = ["-O2", "-w"],
        deps = [Label("@verilator//:verilated")],
        **kwargs
    )
    cc_binary(
        name = name,
        srcs = [testbench, Label("//onespec/rtl:verilator_time.cpp")],
        copts = ["-O2"],
        deps = [":%s_model" % name],
        **kwargs
    )
