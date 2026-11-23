"""`golden_test`: compare a generated file against a checked-in golden."""

load("@bazel_skylib//rules:diff_test.bzl", "diff_test")
load("@rules_shell//shell:sh_binary.bzl", "sh_binary")

def golden_test(name, src, golden, **kwargs):
    """Fails when `src` differs from `golden`.

    Also defines `<name>.update`: `bazel run` it to overwrite the golden
    with the current output after an intended change.

    Args:
      name: test name.
      src: label of the generated file.
      golden: path of the checked-in golden, relative to this package.
      **kwargs: common test attributes.
    """
    update = name + ".update"
    diff_test(
        name = name,
        file1 = src,
        file2 = golden,
        failure_message = "If the change is intended: bazel run //%s:%s" % (native.package_name(), update),
        **kwargs
    )
    sh_binary(
        name = update,
        srcs = ["//tools/golden:update.sh"],
        args = ["$(rootpath %s)" % src, native.package_name() + "/" + golden],
        data = [src],
    )
