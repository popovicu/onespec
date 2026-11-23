#!/bin/sh
# The generated assembler makes one program of several inputs, and names
# the file and line of an error.
set -eu
asm="$PWD/$1"
cd "$TEST_TMPDIR"
printf 'X = 4\n' > defs.s
printf 'nop\njmp X\n' > main.s
"$asm" defs.s main.s out.bin
test "$(od -An -tx1 out.bin | tr -d ' \n')" = "ffffffff20000001"
printf 'nop\n\njmp Y\n' > bad.s
if "$asm" defs.s bad.s out.bin 2> err; then
    echo "FAIL: an unknown name assembled" >&2
    exit 1
fi
grep -q "bad.s:3: UnknownName" err
if "$asm" out.bin 2> err; then
    echo "FAIL: no inputs accepted" >&2
    exit 1
fi
"$asm" --help | grep -q "^usage: asm <in.s>... <out.bin>"
echo PASS
