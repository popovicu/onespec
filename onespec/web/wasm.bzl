"""Builds a Rust `cdylib` as WebAssembly."""

def _wasm_transition_impl(_settings, _attr):
    # Optimized: a debug build is several times larger and slower.
    return {
        "//command_line_option:compilation_mode": "opt",
        "//command_line_option:platforms": str(Label("//onespec/web:wasm32")),
    }

_wasm_transition = transition(
    implementation = _wasm_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:compilation_mode", "//command_line_option:platforms"],
)

def _wasm_impl(ctx):
    wasm = [f for f in ctx.attr.lib[0][DefaultInfo].files.to_list() if f.extension == "wasm"]
    if len(wasm) != 1:
        fail("%s built no single .wasm file" % ctx.attr.lib[0].label)
    out = ctx.actions.declare_file(ctx.label.name + ".wasm")
    ctx.actions.symlink(output = out, target_file = wasm[0])
    return [DefaultInfo(files = depset([out]))]

wasm = rule(
    implementation = _wasm_impl,
    doc = "The `rust_shared_library` `lib`, built for the browser, as <name>.wasm.",
    attrs = {"lib": attr.label(mandatory = True, cfg = _wasm_transition)},
)
