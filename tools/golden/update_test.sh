#!/bin/sh
# update.sh writes the generated content to the golden path, even when the
# golden exists and is read-only.
set -eu
script="$PWD/$1"
export BUILD_WORKSPACE_DIRECTORY="$TEST_TMPDIR/ws"
mkdir -p "$BUILD_WORKSPACE_DIRECTORY/pkg/testdata"
echo old > "$BUILD_WORKSPACE_DIRECTORY/pkg/testdata/g.txt"
chmod a-w "$BUILD_WORKSPACE_DIRECTORY/pkg/testdata/g.txt"
echo new > "$TEST_TMPDIR/gen.txt"
sh "$script" "$TEST_TMPDIR/gen.txt" pkg/testdata/g.txt > /dev/null
test "$(cat "$BUILD_WORKSPACE_DIRECTORY/pkg/testdata/g.txt")" = new
echo PASS
