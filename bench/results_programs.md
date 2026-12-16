# M6.1 results — larger programs (bench/programs_bench.py)

> Historical data: measured with the programs in the previous syntax (v0.4 or earlier), which no longer exists.

Methodology: interleaved execution (A B C D A B C D ...), taskset on CPU 1, 3 warm-up runs, 25 repetitions at -O0 and 15 at -O2, times in ms (wall clock), release build. VM with 2 CPUs, no hardware counters. The 4 executables of each program return the same exit code (checked by the script).

## -O0

### collatz (N=300000, exit=186, -O0)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 242 | 294 | 306 | 310 | 314 | 316 | 19.0 | 1.00x |
| normal | 223 | 266 | 279 | 285 | 288 | 334 | 19.7 | 0.91x |
| sccp | 259 | 278 | 284 | 287 | 289 | 294 | 9.6 | 0.93x |
| sccp+gvn | 222 | 274 | 284 | 286 | 288 | 294 | 15.0 | 0.93x |

### primes (N=1500000, exit=235, -O0)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 187 | 224 | 232 | 243 | 245 | 257 | 20.6 | 1.00x |
| normal | 186 | 228 | 235 | 238 | 241 | 246 | 17.8 | 1.01x |
| sccp | 185 | 216 | 230 | 237 | 244 | 258 | 19.7 | 0.99x |
| sccp+gvn | 185 | 222 | 234 | 237 | 241 | 253 | 18.7 | 1.01x |

### gcd_sum (N=3000, exit=144, -O0)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 279 | 330 | 342 | 349 | 351 | 368 | 18.4 | 1.00x |
| normal | 257 | 317 | 325 | 329 | 334 | 345 | 18.3 | 0.95x |
| sccp | 284 | 313 | 326 | 333 | 335 | 352 | 16.7 | 0.95x |
| sccp+gvn | 291 | 320 | 326 | 330 | 334 | 342 | 11.2 | 0.95x |

### state_machine (N=60000000, exit=224, -O0)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 723 | 806 | 826 | 835 | 869 | 897 | 38.3 | 1.00x |
| normal | 572 | 662 | 679 | 705 | 712 | 721 | 37.7 | 0.82x |
| sccp | 621 | 678 | 690 | 705 | 715 | 726 | 27.5 | 0.84x |
| sccp+gvn | 635 | 664 | 685 | 698 | 703 | 713 | 21.6 | 0.83x |

### redundancy (N=30000000, exit=43, -O0)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 148 | 178 | 188 | 191 | 193 | 198 | 9.9 | 1.00x |
| normal | 142 | 171 | 178 | 181 | 185 | 191 | 11.3 | 0.95x |
| sccp | 161 | 170 | 177 | 180 | 184 | 213 | 9.8 | 0.94x |
| sccp+gvn | 152 | 170 | 177 | 180 | 182 | 185 | 7.2 | 0.94x |

### nested_sum (N=600, exit=147, -O0)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 166 | 205 | 216 | 226 | 231 | 234 | 17.5 | 1.00x |
| normal | 168 | 197 | 207 | 213 | 218 | 228 | 14.0 | 0.96x |
| sccp | 160 | 198 | 210 | 218 | 223 | 231 | 16.0 | 0.97x |
| sccp+gvn | 183 | 195 | 205 | 210 | 212 | 217 | 10.6 | 0.95x |

## -O2

### collatz (N=300000, exit=186, -O2)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 43 | 44 | 45 | 46 | 46 | 46 | 1.2 | 1.00x |
| normal | 43 | 45 | 45 | 46 | 46 | 47 | 1.1 | 1.00x |
| sccp | 37 | 45 | 45 | 45 | 46 | 55 | 3.4 | 1.00x |
| sccp+gvn | 36 | 44 | 45 | 46 | 46 | 46 | 2.4 | 1.00x |

### primes (N=1500000, exit=235, -O2)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 181 | 213 | 227 | 234 | 238 | 238 | 16.0 | 1.00x |
| normal | 199 | 215 | 223 | 231 | 236 | 242 | 12.2 | 0.98x |
| sccp | 184 | 216 | 222 | 233 | 239 | 242 | 15.4 | 0.98x |
| sccp+gvn | 208 | 218 | 230 | 233 | 237 | 238 | 9.6 | 1.02x |

### gcd_sum (N=3000, exit=144, -O2)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 264 | 267 | 278 | 286 | 290 | 292 | 10.0 | 1.00x |
| normal | 266 | 273 | 285 | 289 | 293 | 301 | 9.7 | 1.02x |
| sccp | 271 | 277 | 285 | 286 | 287 | 295 | 6.2 | 1.02x |
| sccp+gvn | 254 | 269 | 279 | 285 | 287 | 296 | 11.3 | 1.00x |

### state_machine (N=60000000, exit=224, -O2)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 252 | 294 | 310 | 319 | 326 | 329 | 21.5 | 1.00x |
| normal | 252 | 298 | 311 | 325 | 326 | 331 | 22.9 | 1.00x |
| sccp | 252 | 302 | 319 | 325 | 327 | 340 | 20.9 | 1.03x |
| sccp+gvn | 252 | 290 | 309 | 320 | 325 | 330 | 23.5 | 0.99x |

### redundancy (N=30000000, exit=43, -O2)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 117 | 120 | 126 | 127 | 128 | 130 | 4.2 | 1.00x |
| normal | 111 | 118 | 126 | 127 | 128 | 131 | 6.0 | 1.00x |
| sccp | 107 | 119 | 124 | 127 | 128 | 129 | 6.4 | 0.99x |
| sccp+gvn | 105 | 119 | 126 | 128 | 129 | 135 | 7.3 | 1.01x |

### nested_sum (N=600, exit=147, -O2)

| variant | min | p25 | median | p75 | p90 | max | std dev | vs 1st |
|---|---|---|---|---|---|---|---|---|
| no-passes | 3 | 3 | 3 | 3 | 4 | 4 | 0.1 | 1.00x |
| normal | 3 | 3 | 3 | 3 | 4 | 4 | 0.1 | 0.99x |
| sccp | 3 | 3 | 3 | 4 | 4 | 4 | 0.3 | 0.99x |
| sccp+gvn | 3 | 3 | 3 | 4 | 4 | 4 | 0.1 | 1.00x |
