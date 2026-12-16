# M4/M7 results — v0.3 reference compiler vs v0.4 (bench/v04_vs_v03.py)

> Historical data: measured with the programs in the previous syntax (v0.4 or earlier), which no longer exists.

Methodology: release build of both compilers (v0.3 is the one in `reference/v0.3`, invoked with `--v03`), taskset on CPU 1, 15 frontend repetitions (median, `--stats`), 8 interleaved runs of the executables (-O2), VM with 2 CPUs. Programs: `reference/v0.3/bench/programs` (v0.3) and `bench/programs` (v0.4) with the N of `programs_bench.py`. The object files (-O0 and -O2) are compared byte by byte.

| program | N | frontend v0.3 (ms) | frontend v0.4 (ms) | object | exe v0.3 / v0.4 (bytes) | run v0.3 (ms) | run v0.4 (ms) | exit |
|---|---|---|---|---|---|---|---|---|
| collatz | 300000 | 0.09 | 0.11 | identical (-O0, -O2) | 15840 / 15840 | 44 | 44 | 186 |
| primes | 1500000 | 0.10 | 0.11 | identical (-O0, -O2) | 16040 / 16040 | 230 | 231 | 235 |
| gcd_sum | 3000 | 0.09 | 0.11 | identical (-O0, -O2) | 16040 / 16040 | 283 | 283 | 144 |
| state_machine | 60000000 | 0.12 | 0.16 | identical (-O0, -O2) | 15840 / 15840 | 312 | 308 | 224 |
| redundancy | 30000000 | 0.08 | 0.10 | identical (-O0, -O2) | 15808 / 15808 | 123 | 124 | 43 |
| nested_sum | 600 | 0.08 | 0.10 | identical (-O0, -O2) | 15808 / 15808 | 2 | 2 | 147 |

Reading: the generated code is identical (object equal byte by byte), so run-time performance is the same by construction; the differences in run time are VM noise. The v0.4 frontend costs ~0.02 ms more (additional analysis), irrelevant next to LLVM. Repeated in M7 after the restructuring (isolated reference); same results as M4. No performance targets are set.
