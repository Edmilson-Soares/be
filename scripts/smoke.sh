#!/bin/sh
# Quick check of a compiler (bin/be, or the one given): runs all the examples in JIT and native and checks
# the `// expect-exit:` and `// expect-out:` of each one. Exits with an error if anything fails. usage: scripts/smoke.sh [be]
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
be=${1:-$here/bin/be}
case $be in /*) ;; *) be=$(pwd)/$be ;; esac
cd "$here"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fail=0; n=0
for f in examples/*.bex; do
    exp=$(sed -n 's|^// expect-exit: *||p' "$f" | head -1)
    sed -n 's|^// expect-out: ||p' "$f" >"$tmp/exp"
    for mode in run "build run"; do
        n=$((n+1))
        set +e
        "$be" $mode "$f" -O2 >"$tmp/out" 2>/dev/null
        code=$?
        set -e
        [ -n "$exp" ] && [ "$code" -ne "$exp" ] && { echo "FAIL $mode $f: exit $code, expected $exp"; fail=1; }
        if ! cmp -s "$tmp/out" "$tmp/exp"; then echo "FAIL $mode $f: unexpected output"; fail=1; fi
    done
done
echo "smoke: $n runs ($(ls examples/*.bex | wc -l) examples x JIT/native), failures=$fail"
[ "$fail" -eq 0 ]
