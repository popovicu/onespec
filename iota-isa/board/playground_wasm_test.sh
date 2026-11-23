#!/bin/sh
# The playground's WebAssembly exports what its page calls.
set -eu
for name in memory playground_alloc playground_run playground_free; do
    grep -q "$name" "$1" || { echo "FAIL: $1 does not export $name" >&2; exit 1; }
done
echo PASS
