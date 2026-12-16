#!/bin/sh
# Compiles crates/be-std for the targets of `be build` and leaves prebuilt/std.pack, which goes inside the compiler.
# usage: scripts/std.sh          this machine and the other targets that rustup has
#        scripts/std.sh --all    every target, as in the downloads (rustup adds what is missing)
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
cd "$here"
all="x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
x86_64-apple-darwin aarch64-apple-darwin x86_64-pc-windows-gnu x86_64-pc-windows-msvc"
if [ "${1:-}" = --all ]; then
    rustup target add $all
    targets=$all
else
    targets=
    for t in $all; do
        [ ! -d "$(rustc --print sysroot)/lib/rustlib/$t/lib" ] || targets="$targets $t"
    done
fi
export MACOSX_DEPLOYMENT_TARGET=11.0
set --
for t in $targets; do
    out=target/be-std/$t/std
    flags=
    library=$out/libbe_std.a
    case $t in
      *-musl) set -- "$@" "$t/libunwind.a=$(rustc --print sysroot)/lib/rustlib/$t/lib/self-contained/libunwind.a" ;;
      *-msvc) flags="-C target-feature=+crt-static" library=$out/be_std.lib ;;
    esac
    cargo rustc --locked -q -p be-std --lib --profile std --crate-type staticlib --target "$t" --target-dir target/be-std -- $flags
    set -- "$@" "$t/libbe_std.a=$library"
done
mkdir -p prebuilt
cargo run --locked -q --release -p std-pack --target-dir target/be-std -- prebuilt/std.pack "$@"
