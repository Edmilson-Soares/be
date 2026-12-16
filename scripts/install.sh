#!/bin/sh
# Builds the compiler and leaves it in lang/bin/be. usage: scripts/install.sh
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
"$here/scripts/bazel.sh" build //:be
mkdir -p "$here/bin"
cp -f "$("$here/scripts/bazel.sh" info bazel-bin 2>/dev/null)/be" "$here/bin/be.new"
chmod 755 "$here/bin/be.new"
mv -f "$here/bin/be.new" "$here/bin/be"
"$here/bin/be" --version
