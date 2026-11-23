#!/bin/sh
# Prints the size of each part of the repository in non-blank lines,
# with Rust unit tests (everything from `#[cfg(test)]` on) counted apart.
# Run from the repository root, or with `bazel run //tools:size`.
set -eu
cd "${BUILD_WORKSPACE_DIRECTORY:-.}"

# Non-blank lines in the given files.
lines() { cat "$@" | grep -c . || true; }

# Non-blank lines before `#[cfg(test)]`, summed over the given Rust files.
code() { for f in "$@"; do sed '/#\[cfg(test)\]/,$d' "$f"; done | grep -c . || true; }

tool=$(find onespec/tool/src -name '*.rs')
row() { printf '| %s | %s |\n' "$1" "$2"; }

echo "| Part | Lines |"
echo "| --- | --- |"
row "Framework Starlark (\`onespec/*.bzl\`, without tests)" "$(lines onespec/spec.bzl onespec/defs.bzl)"
row "OneSpec tool (Rust, without unit tests)" "$(code $tool)"
row "OneSpec tool unit tests" "$(( $(lines $tool) - $(code $tool) ))"
row "Iota spec (\`iota-isa/iota.bzl\`)" "$(lines iota-isa/iota.bzl)"
row "Iota tests and programs" "$(lines iota-isa/*.rs iota-isa/programs/*)"
