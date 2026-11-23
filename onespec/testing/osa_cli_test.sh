#!/bin/sh
# The generated OSA compiler compiles several inputs as one program,
# interprets it, and names the file and line of an error.
set -eu
osa="$PWD/$1"
asm="$PWD/$2"
cd "$TEST_TMPDIR"
printf 'fn twice(x) { return x + x; }\n' > lib.osa
printf 'fn main() {\n  return twice(TOP);\n}\n' > main.osa
printf 'TOP = 0x100\n' > symbols.s
"$osa" --symbols symbols.s --stack-top 'TOP << 4' lib.osa main.osa out.s
"$asm" out.s out.bin
"$osa" --interpret --symbols symbols.s lib.osa main.osa answer
test "$(cat answer)" = "x1=512"
printf 'fn main() {\n  return y;\n}\n' > bad.osa
if "$osa" bad.osa out.s 2> err; then
    echo "FAIL: an unknown name compiled" >&2
    exit 1
fi
grep -q "bad.osa:2:10: unknown name y" err
"$osa" --help | grep -q "^usage: wide_osa"
echo PASS
