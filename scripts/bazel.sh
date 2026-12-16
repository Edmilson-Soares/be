#!/bin/sh
# Bazel with LLVM 19 and the project cache. usage: scripts/bazel.sh build //:be | test //...
here=$(cd "$(dirname "$0")/.." && pwd)
prefix=$LLVM_SYS_191_PREFIX
# llvm-native: the same libraries already compiled, so that linking takes seconds (scripts/native_llvm.py)
for dir in "$here/.toolchain/llvm-native" "$here/.toolchain/llvm" /usr/lib/llvm-19; do
  [ -n "$prefix" ] || { [ -d "$dir" ] && prefix=$dir; }
done
bazel=${BAZEL:-$here/.toolchain/bazel/bazelisk}
[ -x "$bazel" ] || bazel=bazelisk
export BAZELISK_HOME=${BAZELISK_HOME:-$here/.toolchain/bazel/home}
cd "$here"
cmd=$1
shift
exec "$bazel" "$cmd" --action_env=LLVM_SYS_191_PREFIX="$prefix" --disk_cache="$here/.toolchain/bazel/cache" "$@"
