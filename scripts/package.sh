#!/bin/sh
# Leaves dist/be-<version>-<platform>.tar.gz (the compiler, README and examples) and its sha256.
# The packaged compiler runs the examples before it is accepted. usage: scripts/package.sh linux-x86_64
set -eu
platform=${1:?usage: scripts/package.sh <platform>}
here=$(cd "$(dirname "$0")/.." && pwd)
cd "$here"
scripts/install.sh
version=$(bin/be --version | cut -d' ' -f2)
name=be-$version-$platform
rm -rf "dist/$name" "dist/$name.tar.gz"
mkdir -p "dist/$name"
cp bin/be README.md "dist/$name/"
cp -R examples "dist/$name/"
[ ! -f LICENSE ] || cp LICENSE "dist/$name/"
scripts/smoke.sh "dist/$name/be"
tar -czf "dist/$name.tar.gz" -C dist "$name"
rm -rf "dist/$name"
cd dist
if command -v sha256sum >/dev/null; then sha256sum "$name.tar.gz"; else shasum -a 256 "$name.tar.gz"; fi > "$name.tar.gz.sha256"
cat "$name.tar.gz.sha256"
