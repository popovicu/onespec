#!/bin/sh
# Two programs both halt, and end with the same values in each name given:
# registers, such as a0, or device registers, such as console.DATA, for
# the bytes written to them.
# Usage: diff_test.sh <sim> <max steps> <program.bin> <program.bin> <name>...
sim="$1"
steps="$2"
first="$3"
second="$4"
shift 4
count=$#
# Names as a pattern, dots meaning dots; a report line names the value
# before its " = ".
names="$(echo "$@" | sed 's/\./\\./g' | tr ' ' '|')"
for which in first second; do
    if [ "$which" = first ]; then program="$first"; else program="$second"; fi
    out="$TEST_TMPDIR/$which"
    # The simulator fails when a run faults or gives up.
    if ! "$sim" "$program" --max-steps "$steps" > "$out.run"; then
        echo "FAIL: $program did not halt: $(head -1 "$out.run")" >&2
        exit 1
    fi
    grep -E "^ *([^ =]+ )*($names) = " "$out.run" | sed 's/^ *//' > "$out.out"
    if [ "$(wc -l < "$out.out")" -ne "$count" ]; then
        echo "FAIL: $program did not end with every one of: $*" >&2
        exit 1
    fi
done
diff "$TEST_TMPDIR/first.out" "$TEST_TMPDIR/second.out" && echo PASS
