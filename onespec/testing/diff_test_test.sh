#!/bin/sh
# diff_test.sh passes only when both programs halt with the same values.
# Usage: diff_test_test.sh <diff_test.sh> <sim> <halts.bin> <other.bin> <forever.bin>
set -u
script="$1"
sim="$2"
halts="$3"
other="$4"
forever="$5"

passes() {
    "$script" "$sim" 1000 "$@" > "$TEST_TMPDIR/out" 2>&1 || { echo "FAIL: $* failed:"; cat "$TEST_TMPDIR/out"; exit 1; }
}
fails_with() {  # fails_with <expected output> <diff_test.sh arguments>...
    want="$1"
    shift
    if "$script" "$sim" 1000 "$@" > "$TEST_TMPDIR/out" 2>&1; then
        echo "FAIL: $* passed" >&2
        exit 1
    fi
    grep -q -e "$want" "$TEST_TMPDIR/out" || { echo "FAIL: $* did not print '$want':"; cat "$TEST_TMPDIR/out"; exit 1; }
}

passes "$halts" "$halts" x1 x2
fails_with "^[<>] *x1 " "$halts" "$other" x1
fails_with "did not end with every one of: q" "$halts" "$halts" q
# A dot in a name is a dot, not any character.
fails_with "did not end with every one of: x.2" "$halts" "$halts" x.2
# Two different programs under the same file name.
mkdir -p "$TEST_TMPDIR/one" "$TEST_TMPDIR/two"
cp "$halts" "$TEST_TMPDIR/one/same.bin"
cp "$other" "$TEST_TMPDIR/two/same.bin"
fails_with "^[<>] *x1 " "$TEST_TMPDIR/one/same.bin" "$TEST_TMPDIR/two/same.bin" x1
# Both give up with the same registers, but neither halted.
fails_with "did not halt: gave up after 1000 steps" "$forever" "$forever" x1
echo PASS
