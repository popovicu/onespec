#!/bin/sh
# Usage: update.sh <generated file> <golden path relative to the workspace>
set -eu
dest="$BUILD_WORKSPACE_DIRECTORY/$2"
mkdir -p "$(dirname "$dest")"
rm -f "$dest"
cat "$1" > "$dest"
echo "updated $2"
