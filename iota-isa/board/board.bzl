"""Iota's board: RAM, a console, a timer, and test input on Iota's bus.

The devices are OneSpec's parts; `BUILD.bazel` makes each a device target,
and `BOARD` places those targets, with `//onespec/stdin` for input.
"""

load("//onespec:defs.bzl", "at", "system")

BOARD = system(
    "iota_board",
    devices = [
        at(0x0000, "ram", ":ram"),
        at(0xFF00, "console", ":console"),
        at(0xFF02, "timer", ":timer"),
        at(0xFF04, "input", "//onespec/stdin"),
    ],
    doc = "Iota with 65280 bytes of RAM, a console, a timer, and input from the simulator's standard input.",
)
