#!/bin/sh
# trace_test.sh compares how runs end, not only their traces: stand-in
# simulators with the same instructions must fail if one halts and the
# other gives up, if a level output ends differently, or if an instruction
# writes differently, and pass if both end the same.
set -u
check="$PWD/onespec/rtl/trace_test.sh"
cd "$TEST_TMPDIR"
fake() {  # fake <name> <first line> <last lines>...
    f="$1"
    printf '#!/bin/sh\necho "%s"\n' "$2" > "$f"
    shift 2
    for line in "$@"; do printf 'echo "%s"\n' "$line" >> "$f"; done
    chmod +x "$f"
}
differs() {  # differs <what> <line the hardware's side shows>
    if "$check" ./rtl ./sim program 10 > out; then
        echo "FAIL: $1"
        exit 1
    fi
    grep -q "^> $2" out || { echo "FAIL: the difference was not shown"; cat out; exit 1; }
}
step="0x0 x1=0x1 mem[0x10]=0x48"
fake sim "$step" "halted after 1 steps: the instruction at 0x0 jumps to itself" "level pins.leds: 0x69"
fake rtl "$step" "halted after 1 steps" "level pins.leds: 0x69"
"$check" ./rtl ./sim program 10 > out || { echo "FAIL: matching runs failed"; cat out; exit 1; }
fake rtl "$step" "gave up after 1 steps" "level pins.leds: 0x69"
differs "a run that gave up matched one that halted" "gave up after 1 steps"
fake rtl "$step" "halted after 1 steps" "level pins.leds: 0x0"
differs "runs whose levels end differently matched" "level pins.leds: 0x0"
fake rtl "0x0 x1=0x1 mem[0x10]=0x49" "halted after 1 steps" "level pins.leds: 0x69"
differs "runs that write differently matched" "0x0 x1=0x1 mem\\[0x10\\]=0x49"
# A flashed rtl holds its program, so it is given only the step limit.
printf '#!/bin/sh\n[ "$*" = 10 ] || exit 1\necho "%s"\necho "halted after 1 steps"\necho "level pins.leds: 0x69"\n' "$step" > rtl
"$check" ./rtl ./sim program 10 /dev/null flashed > out || { echo "FAIL: a flashed rtl got more than the step limit"; cat out; exit 1; }
echo PASS
