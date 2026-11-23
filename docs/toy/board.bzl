load("@onespec//onespec:defs.bzl", "at", "system")

BOARD = system("board", devices = [
    at(0x0000, "ram", ":ram"),
    at(0xFF00, "console", ":console"),
])
