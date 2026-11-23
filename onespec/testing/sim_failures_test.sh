#!/bin/sh
# The generated simulators fail, saying why, when a program does not halt,
# faults, or ends with the wrong state or writes to devices, or is run wrongly.
set -u
sim="$PWD/$1"
forever="$PWD/$2"
halts="$PWD/$3"
system_sim="$PWD/$4"
system_program="$PWD/$5"
out="$TEST_TMPDIR/out"

fails_with() {  # fails_with <expected output> <sim arguments>...
    want="$1"
    shift
    if "$sim" "$@" > "$out" 2>&1; then
        echo "FAIL: $* succeeded" >&2
        exit 1
    fi
    if ! grep -q -e "$want" "$out"; then
        echo "FAIL: $* did not print '$want':" >&2
        cat "$out" >&2
        exit 1
    fi
}

fails_with "gave up after 10 steps" "$forever" --max-steps 10
fails_with "fault after 0 steps: Illegal" /dev/null
fails_with "expected x1 = 0x0, got 0xfffffffe" "$halts" --expect x1=0
fails_with "no register named q" "$halts" --expect q=0
"$sim" "$halts" --expect x2=1 > "$out" || { echo "FAIL: correct expectation"; exit 1; }
"$sim" --help | grep -q "^usage: .* <program.bin> \[--max-steps N\] \[--trace\]" || { echo "FAIL: --help"; exit 1; }
# A trace: each instruction's address, then the registers it changed.
"$sim" "$halts" --trace | head -1 | grep -qx "0x0 x1=0xfffffffe" || { echo "FAIL: --trace"; "$sim" "$halts" --trace | head -3; exit 1; }
fails_with "no program given" --max-steps 10
fails_with "--max-steps needs a number" "$halts" --max-steps
fails_with "ten is not a number" "$halts" --max-steps ten
fails_with "unknown option --nope" "$halts" --nope
fails_with "more than one program" "$halts" "$halts"
fails_with "cannot read /nonexistent" /nonexistent

printf 'Ho' > "$TEST_TMPDIR/ho"
sim="$system_sim"
"$sim" --help | grep -q "expect-writes DEVICE.REGISTER=FILE" || { echo "FAIL: system --help"; exit 1; }
# A trace line shows each level output its instruction changed.
"$sim" "$system_program" --trace | grep -q "^0x18 .* pins.leds=0x69$" || { echo "FAIL: level change in --trace"; exit 1; }
head -c 70000 /dev/zero | tr '\0' '\377' > "$TEST_TMPDIR/big"
fails_with "the program is 70000 bytes, but memory did not keep the byte at 0x" "$TEST_TMPDIR/big"
fails_with 'expected serial.DATA = "Ho", got "Hi"' "$system_program" --expect-writes "serial.DATA=$TEST_TMPDIR/ho"
fails_with "no device register named serial.RX" "$system_program" --expect-writes "serial.RX=$TEST_TMPDIR/ho"
echo PASS
