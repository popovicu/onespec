#!/bin/sh
# Runs the conformance corpus on the core in Verilator and on the reference
# simulator: every case must end with the same pc, registers, and memory.
# Usage: corpus_test.sh <isa>_corpus <isa>_rtl
set -u
corpus="$PWD/$1"
rtl="$PWD/$2"
cd "$TEST_TMPDIR"
"$corpus" cases > want || { echo "FAIL: the corpus program failed"; exit 1; }
"$rtl" --corpus cases > got
test -s want || { echo "FAIL: no cases"; exit 1; }
if diff want got > diff; then
    echo "PASS: $(wc -l < want) cases"
    exit 0
fi
echo "FAIL: the reference (<) and the core (>) differ:"
head -20 diff
exit 1
