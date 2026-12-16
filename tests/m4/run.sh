#!/bin/sh
# M4 tests: like those of M2 (JIT, native, no leaks; `cerr_*` refused).
dir=$(cd "$(dirname "$0")" && pwd)
be=${BE:-$dir/../../target/release/be}
fail=0
tmp=$(mktemp -d)
for f in "$dir"/*.bex; do
  name=$(basename "$f" .bex)
  case $name in
    cerr_*)
      $be jit "$f" >"$tmp/out" 2>"$tmp/err"; got=$?
      if [ $got != 1 ] || ! grep -qF -- "$(cat "${f%.bex}.msg")" "$tmp/err"; then
        echo "FAIL $name: exit $got"; head -5 "$tmp/err"; fail=1
      fi ;;
    err_*)
      # `.msg`: text on stderr; `.has`: line that stdout must have
      for mode in jit "run -O2"; do
        $be $mode "$f" >"$tmp/out" 2>"$tmp/err"; got=$?
        [ $got = 1 ] || { echo "FAIL $name ($mode): exit $got"; head -5 "$tmp/err"; fail=1; }
        if [ -f "${f%.bex}.msg" ] && ! grep -qxF -- "$(cat "${f%.bex}.msg")" "$tmp/err"; then
          echo "FAIL $name ($mode): message"; head -5 "$tmp/err"; fail=1
        fi
        if [ -f "${f%.bex}.has" ] && ! grep -qxF -- "$(cat "${f%.bex}.has")" "$tmp/out"; then
          echo "FAIL $name ($mode): missing output"; fail=1
        fi
      done ;;
    *)
      for mode in "jit -O0" "jit -O2" "run -O0" "run -O2" "run --gvn --sccp -O2" "run --no-opt -O0"; do
        BE_MEMCHECK=1 $be $mode "$f" >"$tmp/out" 2>"$tmp/err"; got=$?
        if [ $got != 0 ] || ! cmp -s "$tmp/out" "${f%.bex}.out" || ! grep -qx "be: 0 strings live" "$tmp/err"; then
          echo "FAIL $name ($mode): exit $got"; diff "${f%.bex}.out" "$tmp/out" | head -10; head -5 "$tmp/err"; fail=1
        fi
      done ;;
  esac
  echo "done $name"
done
rm -rf "$tmp"
exit $fail
