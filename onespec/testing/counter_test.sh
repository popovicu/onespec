#!/bin/sh
# The counter, built by Verilator, counts to 15 and wraps to 0.
set -eu
out="$("$1")"
test "$(echo "$out" | tr '\n' ' ')" = "1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 0 1 2 3 4 "
echo PASS
