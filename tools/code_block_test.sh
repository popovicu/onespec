#!/bin/sh
# Checks that a document shows files as they are: each file is, whole, one
# of the document's code blocks.
#
# Usage: code_block_test.sh <doc.md> <file>...

set -eu
doc=$1
shift
blocks=$TEST_TMPDIR/blocks
mkdir -p "$blocks"

# Each code block to a file of its own.
awk -v dir="$blocks" '
    /^```/ && !open { n++; f = dir "/" n; printf "" > f; open = 1; next }
    /^```/ { close(f); open = 0; next }
    open { print > f }
' "$doc"

status=0
for file in "$@"; do
    found=
    for b in "$blocks"/*; do
        cmp -s "$file" "$b" && found=1
    done
    if [ -z "$found" ]; then
        echo "$doc has no code block that is $file"
        status=1
    fi
done
exit $status
