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
      for mode in jit "build run -O2"; do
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
      for mode in "jit -O0" "jit -O2" "build run -O0" "build run -O2" "build run --gvn --sccp -O2" "build run --no-opt -O0"; do
        BE_MEMCHECK=1 $be $mode "$f" >"$tmp/out" 2>"$tmp/err"; got=$?
        if [ $got != 0 ] || ! cmp -s "$tmp/out" "${f%.bex}.out" || ! grep -qx "be: 0 strings live" "$tmp/err"; then
          echo "FAIL $name ($mode): exit $got"; diff "${f%.bex}.out" "$tmp/out" | head -10; head -5 "$tmp/err"; fail=1
        fi
      done ;;
  esac
  echo "done $name"
done
# the same with several cores, many times: what could go wrong depends on the moment
$be build "$dir/cores.bex" -o "$tmp/cores" >/dev/null || fail=1
for n in 2 3 4 8 32; do
  for i in 1 2 3 4 5 6; do
    BE_CORES=$n BE_MEMCHECK=1 "$tmp/cores" >"$tmp/out" 2>"$tmp/err"; got=$?
    if [ $got != 0 ] || ! cmp -s "$tmp/out" "$dir/cores.out" || ! grep -qx "be: 0 strings live" "$tmp/err"; then
      echo "FAIL cores (BE_CORES=$n): exit $got"; diff "$dir/cores.out" "$tmp/out" | head -10; head -5 "$tmp/err"; fail=1
    fi
  done
done
for i in 1 2 3 4 5; do
  BE_CORES=4 $be jit "$dir/shared.bex" >"$tmp/out" 2>"$tmp/err"; got=$?
  if [ $got != 0 ] || grep -qvxE "be: (0 strings live|reclaimed [0-9]+ values of [0-9]+ discarded tasks)" "$tmp/err" || ! cmp -s "$tmp/out" "$dir/shared.out"; then
    echo "FAIL shared (BE_CORES=4): exit $got"; diff "$dir/shared.out" "$tmp/out" | head -5; head -5 "$tmp/err"; fail=1
  fi
done
for name in err_deadlock err_deadlock_tasks err_send_closed err_select_closed err_close_blocked; do
  BE_CORES=4 $be jit "$dir/$name.bex" >"$tmp/out" 2>"$tmp/err"; got=$?
  if [ $got != 1 ] || ! grep -qxF -- "$(cat "$dir/$name.msg")" "$tmp/err"; then
    echo "FAIL $name (BE_CORES=4): exit $got"; head -5 "$tmp/err"; fail=1
  fi
done
echo "done cores"
rm -rf "$tmp"
exit $fail
