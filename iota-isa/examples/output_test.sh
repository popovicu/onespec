#!/bin/sh
# Runs a tool on an input and compares what it prints with what is expected.
# Usage: output_test.sh <tool> <input> <expected output>
set -eu
"$1" "$2" > "$TEST_TMPDIR/out"
diff -u "$3" "$TEST_TMPDIR/out"
