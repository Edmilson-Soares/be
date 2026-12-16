#!/bin/sh
# Builds the compiler and leaves it in lang/bin/be. usage: scripts/install.sh
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$here/bin"
case "$(uname -s)" in MINGW*|MSYS*) # Bazel is not set up for Windows
    # with the target explicit: without it, llvm-sys looks for static system libraries
    "$here/scripts/std.sh" ${BE_STD:-}
    (cd "$here" && cargo build --release --locked --target x86_64-pc-windows-msvc)
    cp -f "$here/target/x86_64-pc-windows-msvc/release/be.exe" "$here/bin/be.exe"
    exec "$here/bin/be.exe" --version ;;
esac
"$here/scripts/bazel.sh" build //:be
cp -f "$("$here/scripts/bazel.sh" info bazel-bin 2>/dev/null)/be" "$here/bin/be.new"
chmod 755 "$here/bin/be.new"
mv -f "$here/bin/be.new" "$here/bin/be"
"$here/bin/be" --version
