#!/bin/sh
# Checks that the tutorial shows Toy as it is: each source file is one of
# its code blocks, and every rule its other Starlark blocks call is in
# BUILD.bazel as written.
#
# Usage: tutorial_test.sh <tutorial.md> <BUILD.bazel> <source>...

set -eu
tutorial=$1
build=$2
shift 2
blocks=$TEST_TMPDIR/blocks
mkdir -p "$blocks"

# Each code block to a file of its own, named by its number and language.
awk -v dir="$blocks" '
    /^```/ && !open { n++; f = dir "/" n "." substr($0, 4); printf "" > f; open = 1; next }
    /^```/ { close(f); open = 0; next }
    open { print > f }
' "$tutorial"

status=0
for src in "$@"; do
    found=
    for b in "$blocks"/*; do
        if cmp -s "$src" "$b"; then
            found=1
            rm "$b"
        fi
    done
    if [ -z "$found" ]; then
        echo "$tutorial has no code block that is $(basename "$src")"
        status=1
    fi
done

# What is left of the Starlark, but MODULE.bazel, are BUILD snippets. Each
# statement in them, loads aside, must be in BUILD.bazel.
for b in "$blocks"/*.starlark; do
    head -n 1 "$b" | grep -q '^module(' && continue
    awk -v build="$build" '
        BEGIN { while ((getline line < build) > 0) text = text line "\n" }
        function check() {
            if (s != "" && s !~ /^load\(/ && index(text, s) == 0) {
                printf "not in BUILD.bazel as the tutorial shows it:\n%s", s
                bad = 1
            }
            s = ""
        }
        /^$/ { check(); next }
        { s = s $0 "\n" }
        END { check(); exit bad }
    ' "$b" || status=1
done
exit $status
