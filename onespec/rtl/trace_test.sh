#!/bin/sh
# The core in Verilator retires the same instructions, with the same
# effects on registers, as the simulator, and the run ends the same way.
# Usage: trace_test.sh <rtl> <sim> <program.bin> <max steps> [stdin [flashed]]
# Both runs read the same standard input: the file, or none. A flashed rtl
# already holds the program, so it is not given it.
input="${5:-/dev/null}"
if [ "${6:-}" = flashed ]; then
    rtl="$("$1" "$4" < "$input")"
else
    rtl="$("$1" "$3" "$4" < "$input")"
fi
# Each instruction and what it wrote, how the run ended without the
# simulator's detail, and what each level output holds.
keep() { grep -E '^(0x|halted|fault|gave up|level )' | sed -E '/^level /!s/:.*//'; }
echo "$rtl" | keep > "$TEST_TMPDIR/rtl.trace"
"$2" "$3" --trace --max-steps "$4" < "$input" | keep > "$TEST_TMPDIR/sim.trace"
test -s "$TEST_TMPDIR/sim.trace" || { echo "FAIL: no trace"; exit 1; }
if diff "$TEST_TMPDIR/sim.trace" "$TEST_TMPDIR/rtl.trace" > "$TEST_TMPDIR/trace.diff"; then
    echo "PASS: $(grep -c '^0x' "$TEST_TMPDIR/sim.trace") instructions"
    exit 0
fi
echo "FAIL: the simulator (<) and the hardware (>) differ:"
head -20 "$TEST_TMPDIR/trace.diff"
exit 1
