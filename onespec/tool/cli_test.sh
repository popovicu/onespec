#!/bin/sh
# End-to-end checks of the `onespec` command line.
set -eu
tool="$PWD/$1"
golden="$PWD/$2"
out="$TEST_TMPDIR/out.json"

# Checking a canonical spec reproduces it exactly.
"$tool" check "$golden" "$out"
cmp "$golden" "$out"

# Malformed input fails with a message.
echo '{"name": 1}' > "$TEST_TMPDIR/bad.json"
if "$tool" check "$TEST_TMPDIR/bad.json" "$out" 2> "$TEST_TMPDIR/err"; then
    echo "FAIL: malformed spec accepted" >&2
    exit 1
fi
grep -q "error: malformed spec" "$TEST_TMPDIR/err"

# Wrong usage fails with a message.
if "$tool" 2> "$TEST_TMPDIR/err"; then
    echo "FAIL: no-argument call accepted" >&2
    exit 1
fi
grep -q "usage:" "$TEST_TMPDIR/err"
echo PASS
